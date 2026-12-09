// SPDX-License-Identifier: GPL-2.0
/*
 * Kernel tuner extension.
 *
 * Writes runtime tunables on behalf of the manager and can lock them, so that
 * a value the user picked (a cpufreq governor, a devfreq max, an I/O
 * scheduler, a vm sysctl, ...) is not overwritten by vendor daemons or init
 * triggers afterwards.
 *
 * The lock filters the write() path only (security_file_permission with
 * MAY_WRITE, which every vfs write, splice and io_uring write goes through).
 * State a driver changes internally, such as thermal throttling through freq
 * QoS, is deliberately untouched, so a lock can never defeat thermal
 * protection.
 *
 * Only regular files on sysfs and procfs are accepted, checked on the
 * resolved inode.
 */
#include <linux/atomic.h>
#include <linux/err.h>
#include <linux/fs.h>
#include <linux/magic.h>
#include <linux/mutex.h>
#include <linux/namei.h>
#include <linux/path.h>
#include <linux/rcupdate.h>
#include <linux/sched.h>
#include <linux/security.h>
#include <linux/stddef.h>
#include <linux/string.h>
#include <linux/uaccess.h>
#include <linux/version.h>

#include "kernel_tuner.h"
#include "hook/lsm_hook.h"
#include "klog.h" // IWYU pragma: keep

struct tuner_lock_entry {
    /* NULL when the slot is free. Read locklessly by the write filter. */
    struct inode *inode;
    struct path path;
    atomic64_t blocked;
    char path_str[KSU_TUNER_PATH_MAX];
    char value[KSU_TUNER_VALUE_MAX];
};

static DEFINE_MUTEX(tuner_mutex);
static struct tuner_lock_entry tuner_locks[KSU_TUNER_MAX_LOCKS];
/* Number of live locks; the filter's fast path bails out when it is 0. */
static atomic_t tuner_nr_locked = ATOMIC_INIT(0);
static atomic64_t tuner_total_blocked = ATOMIC64_INIT(0);
/* Task currently writing through this extension; its writes bypass locks. */
static struct task_struct *tuner_writer;
static bool tuner_hooked;

typedef int (*file_permission_fn)(struct file *file, int mask);

static int ksu_tuner_file_permission(struct file *file, int mask);

static struct ksu_lsm_hook tuner_file_permission_hook =
    KSU_LSM_HOOK_INIT(file_permission, "selinux_file_permission", ksu_tuner_file_permission, 0);

static int ksu_tuner_call_orig(struct file *file, int mask)
{
    file_permission_fn orig = (file_permission_fn)READ_ONCE(tuner_file_permission_hook.original);

    return orig ? orig(file, mask) : 0;
}

static int ksu_tuner_file_permission(struct file *file, int mask)
{
    struct inode *inode;
    int i;

    if (likely(!atomic_read(&tuner_nr_locked)) || !(mask & MAY_WRITE) || !file)
        return ksu_tuner_call_orig(file, mask);

    if (READ_ONCE(tuner_writer) == current)
        return ksu_tuner_call_orig(file, mask);

    inode = file_inode(file);
    if (!inode)
        return ksu_tuner_call_orig(file, mask);

    rcu_read_lock();
    for (i = 0; i < KSU_TUNER_MAX_LOCKS; i++) {
        if (READ_ONCE(tuner_locks[i].inode) != inode)
            continue;
        atomic64_inc(&tuner_locks[i].blocked);
        atomic64_inc(&tuner_total_blocked);
        rcu_read_unlock();
        pr_info_ratelimited("kernel_tuner: blocked write to locked node by %s[%d]\n", current->comm,
                            task_pid_nr(current));
        return -EPERM;
    }
    rcu_read_unlock();

    return ksu_tuner_call_orig(file, mask);
}

/* Caller holds tuner_mutex. The hook stays installed until module exit. */
static int tuner_ensure_hooked(void)
{
    int ret;

    if (tuner_hooked)
        return 0;

    ret = ksu_lsm_hook(&tuner_file_permission_hook);
    if (ret) {
        pr_err("kernel_tuner: failed to hook file_permission: %d\n", ret);
        return ret;
    }

    tuner_hooked = true;
    pr_info("kernel_tuner: write filter installed\n");
    return 0;
}

static bool tuner_path_syntax_ok(const char *path)
{
    const char *p;

    if (strncmp(path, "/sys/", 5) && strncmp(path, "/proc/sys/", 10))
        return false;

    /* No ".." component: /proc/sys/../<pid>/ must not reach other proc files. */
    for (p = path; (p = strstr(p, "..")) != NULL; p += 2) {
        bool starts = p == path || p[-1] == '/';
        bool ends = p[2] == '\0' || p[2] == '/';

        if (starts && ends)
            return false;
    }

    return true;
}

/* Resolve and validate `path`. On success the caller owns a reference in *out. */
static int tuner_resolve(const char *path, struct path *out)
{
    struct inode *inode;
    unsigned long magic;
    int ret;

    if (!tuner_path_syntax_ok(path))
        return -EINVAL;

    ret = kern_path(path, LOOKUP_FOLLOW, out);
    if (ret)
        return ret;

    inode = d_inode(out->dentry);
    magic = inode ? inode->i_sb->s_magic : 0;
    if (!inode || !S_ISREG(inode->i_mode) || (magic != SYSFS_MAGIC && magic != PROC_SUPER_MAGIC)) {
        path_put(out);
        return -EINVAL;
    }

    return 0;
}

/*
 * Write `len` bytes to `path`. `kvalue` is a kernel copy of the value and
 * `uvalue` the same bytes in the caller's memory.
 *
 * kernel_write() only accepts ->write_iter files before 5.13, while kernfs
 * (sysfs) only grew ->write_iter in 5.13. For files that still have a plain
 * ->write the caller's buffer is handed to it directly; this always runs from
 * the ioctl, so the user pointer is valid in the current mm.
 */
static int tuner_write(const char *path, const char *kvalue, const char __user *uvalue, size_t len)
{
    struct file *file;
    loff_t pos = 0;
    ssize_t written;

    file = filp_open(path, O_WRONLY, 0);
    if (IS_ERR(file))
        return PTR_ERR(file);

    if (!(file->f_mode & FMODE_CAN_WRITE)) {
        written = -EINVAL;
        goto out;
    }

    WRITE_ONCE(tuner_writer, current);
    if (file->f_op->write_iter && !file->f_op->write)
        written = kernel_write(file, kvalue, len, &pos);
    else if (file->f_op->write)
        written = file->f_op->write(file, uvalue, len, &pos);
    else
        written = -EINVAL;
    WRITE_ONCE(tuner_writer, NULL);

out:
    filp_close(file, NULL);
    if (written < 0)
        return written;
    return (size_t)written == len ? 0 : -EIO;
}

static int tuner_find_locked(const struct inode *inode)
{
    int i;

    for (i = 0; i < KSU_TUNER_MAX_LOCKS; i++) {
        if (tuner_locks[i].inode == inode)
            return i;
    }
    return -1;
}

static int tuner_find_free(void)
{
    int i;

    for (i = 0; i < KSU_TUNER_MAX_LOCKS; i++) {
        if (!tuner_locks[i].inode)
            return i;
    }
    return -1;
}

/* Caller holds tuner_mutex. */
static void tuner_release_slot(int idx)
{
    struct tuner_lock_entry *entry = &tuner_locks[idx];
    struct path path = entry->path;

    WRITE_ONCE(entry->inode, NULL);
    atomic_dec(&tuner_nr_locked);
    /* No filter call may still compare against this inode once it is freed. */
    synchronize_rcu();
    memset(&entry->path, 0, sizeof(entry->path));
    entry->path_str[0] = '\0';
    entry->value[0] = '\0';
    atomic64_set(&entry->blocked, 0);
    path_put(&path);
}

static int tuner_do_write(struct ksu_tuner_cmd *cmd, const char __user *uvalue)
{
    struct path path;
    struct inode *inode;
    size_t len;
    int idx;
    int ret;

    if (cmd->flags & ~KSU_TUNER_FLAG_LOCK)
        return -EINVAL;
    len = strnlen(cmd->value, sizeof(cmd->value));
    if (len == 0 || len >= sizeof(cmd->value))
        return -EINVAL;

    ret = tuner_resolve(cmd->path, &path);
    if (ret)
        return ret;
    inode = d_inode(path.dentry);

    mutex_lock(&tuner_mutex);

    ret = tuner_write(cmd->path, cmd->value, uvalue, len);
    if (ret)
        goto out_put;

    if (!(cmd->flags & KSU_TUNER_FLAG_LOCK)) {
        /* Keep an existing lock in step with what was just written. */
        idx = tuner_find_locked(inode);
        if (idx >= 0)
            strscpy(tuner_locks[idx].value, cmd->value, sizeof(tuner_locks[idx].value));
        goto out_put;
    }

    idx = tuner_find_locked(inode);
    if (idx >= 0) {
        strscpy(tuner_locks[idx].value, cmd->value, sizeof(tuner_locks[idx].value));
        goto out_put;
    }

    ret = tuner_ensure_hooked();
    if (ret)
        goto out_put;

    idx = tuner_find_free();
    if (idx < 0) {
        ret = -ENOSPC;
        goto out_put;
    }

    /* The slot keeps the reference taken by tuner_resolve(). */
    tuner_locks[idx].path = path;
    strscpy(tuner_locks[idx].path_str, cmd->path, sizeof(tuner_locks[idx].path_str));
    strscpy(tuner_locks[idx].value, cmd->value, sizeof(tuner_locks[idx].value));
    atomic64_set(&tuner_locks[idx].blocked, 0);
    atomic_inc(&tuner_nr_locked);
    smp_wmb();
    WRITE_ONCE(tuner_locks[idx].inode, inode);
    mutex_unlock(&tuner_mutex);
    pr_info("kernel_tuner: locked %s = %s\n", cmd->path, cmd->value);
    return 0;

out_put:
    mutex_unlock(&tuner_mutex);
    path_put(&path);
    return ret;
}

static int tuner_do_unlock(struct ksu_tuner_cmd *cmd)
{
    struct path path;
    int idx;
    int ret;

    ret = tuner_resolve(cmd->path, &path);
    if (ret)
        return ret;

    mutex_lock(&tuner_mutex);
    idx = tuner_find_locked(d_inode(path.dentry));
    if (idx < 0) {
        ret = -ENOENT;
    } else {
        tuner_release_slot(idx);
        ret = 0;
    }
    mutex_unlock(&tuner_mutex);

    path_put(&path);
    return ret;
}

static void tuner_clear_all(void)
{
    /* 1 KiB: static rather than on the stack, serialised by tuner_mutex. */
    static struct path paths[KSU_TUNER_MAX_LOCKS];
    int n = 0;
    int i;

    mutex_lock(&tuner_mutex);
    for (i = 0; i < KSU_TUNER_MAX_LOCKS; i++) {
        struct tuner_lock_entry *entry = &tuner_locks[i];

        if (!entry->inode)
            continue;
        WRITE_ONCE(entry->inode, NULL);
        atomic_dec(&tuner_nr_locked);
        paths[n++] = entry->path;
        memset(&entry->path, 0, sizeof(entry->path));
        entry->path_str[0] = '\0';
        entry->value[0] = '\0';
        atomic64_set(&entry->blocked, 0);
    }
    if (n) {
        /* One grace period covers every slot cleared above. */
        synchronize_rcu();
        for (i = 0; i < n; i++)
            path_put(&paths[i]);
    }
    mutex_unlock(&tuner_mutex);
}

static int tuner_do_list(struct ksu_tuner_cmd *cmd)
{
    u32 seen = 0;
    int ret = -ENOENT;
    int i;

    mutex_lock(&tuner_mutex);
    cmd->count = atomic_read(&tuner_nr_locked);
    for (i = 0; i < KSU_TUNER_MAX_LOCKS; i++) {
        if (!tuner_locks[i].inode)
            continue;
        if (seen++ != cmd->index)
            continue;
        strscpy(cmd->path, tuner_locks[i].path_str, sizeof(cmd->path));
        strscpy(cmd->value, tuner_locks[i].value, sizeof(cmd->value));
        cmd->blocked = atomic64_read(&tuner_locks[i].blocked);
        ret = 0;
        break;
    }
    mutex_unlock(&tuner_mutex);

    return ret;
}

int ksu_extension_kernel_tuner_io(u32 id, void __user *raw)
{
    struct ksu_tuner_cmd *cmd;
    int ret;

    if (!raw)
        return -EFAULT;

    /* ~400 bytes: keep it off the ioctl stack. */
    cmd = kzalloc(sizeof(*cmd), GFP_KERNEL);
    if (!cmd)
        return -ENOMEM;

    if (copy_from_user(cmd, raw, sizeof(*cmd))) {
        ret = -EFAULT;
        goto out;
    }
    cmd->path[sizeof(cmd->path) - 1] = '\0';

    switch (cmd->op) {
    case KSU_TUNER_IO_WRITE:
        ret = tuner_do_write(cmd, (const char __user *)raw + offsetof(struct ksu_tuner_cmd, value));
        break;
    case KSU_TUNER_IO_UNLOCK:
        ret = tuner_do_unlock(cmd);
        break;
    case KSU_TUNER_IO_LIST:
        memset(cmd->path, 0, sizeof(cmd->path));
        memset(cmd->value, 0, sizeof(cmd->value));
        cmd->blocked = 0;
        ret = tuner_do_list(cmd);
        /* count is meaningful even past the end of the list */
        if (ret == 0 || ret == -ENOENT) {
            if (copy_to_user(raw, cmd, sizeof(*cmd)))
                ret = -EFAULT;
        }
        break;
    case KSU_TUNER_IO_CLEAR:
        tuner_clear_all();
        ret = 0;
        break;
    case KSU_TUNER_IO_STATS:
        mutex_lock(&tuner_mutex);
        cmd->count = atomic_read(&tuner_nr_locked);
        cmd->index = KSU_TUNER_MAX_LOCKS;
        cmd->blocked = atomic64_read(&tuner_total_blocked);
        cmd->flags = tuner_hooked ? KSU_TUNER_STAT_HOOKED : 0;
        mutex_unlock(&tuner_mutex);
        ret = copy_to_user(raw, cmd, sizeof(*cmd)) ? -EFAULT : 0;
        break;
    default:
        ret = -EINVAL;
        break;
    }

out:
    kfree(cmd);
    return ret;
}

int ksu_extension_kernel_tuner_wipe(u32 id)
{
    tuner_clear_all();
    return 0;
}

void ksu_kernel_tuner_exit(void)
{
    /* The LSM hooks are already restored by ksu_lsm_hook_exit(). */
    tuner_clear_all();
}
