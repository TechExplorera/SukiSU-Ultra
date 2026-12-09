# Kernel manager (`kernel_tuner` extension)

The kernel manager lets the manager app tune runtime kernel parameters
(CPU, GPU, memory, I/O, network, scheduler), **lock** them so vendor daemons
cannot overwrite them, and reapply them on every boot. It works the same in
built-in kernels (source patch) and in the LKM.

## Layers

| Layer | Files | Role |
|-------|-------|------|
| UAPI | `uapi/extension.h` (`KSU_EXTENSION_KERNEL_TUNER = 6`, `struct ksu_tuner_cmd`) | ioctl payload shared by kernel, ksud and manager |
| Kernel | `kernel/extension/kernel_tuner.{c,h}` | writes values, holds up to 64 locks, filters writes to locked nodes |
| ksud | `userspace/ksud/src/kernel_tuner.rs`, `kernel_tuner_probe.rs` | discovery, persistence, boot replay, CLI |
| Manager | `ui/screen/extensions/KernelTuner*.kt` | "Kernel manager" screen (Material and Miuix) |

## How a lock works

A lock is enforced in the `file_permission` LSM hook (patched into the
`selinux_file_permission` slot through `ksu_lsm_hook`, installed the first
time a lock is created). Every `write()`, `splice` and io_uring write to a
locked inode returns `-EPERM`, except writes made by the extension itself.

Only the file write path is filtered. State a driver changes internally,
for example thermal throttling through freq QoS, is never blocked, so a
locked maximum frequency cannot defeat thermal protection.

Accepted nodes: regular files on sysfs or procfs, under `/sys/` or
`/proc/sys/`, with no `..` component. The filesystem type is checked on the
resolved inode, so symlinks cannot redirect a lock elsewhere.

On kernels where kernfs still lacks `write_iter` (before 5.13),
`kernel_write()` cannot write sysfs. The extension then calls the file's
`->write` with the caller's buffer from the ioctl payload.

## ksud CLI

```
ksud extension kernel-tuner probe            # JSON: every tunable, lock and boot state
ksud extension kernel-tuner status           # JSON: support, locks, blocked writes
ksud extension kernel-tuner locks            # JSON: locks held by the kernel
ksud extension kernel-tuner set --path P --value=V [--lock] [--save]
ksud extension kernel-tuner unlock --path P  # keep the saved value
ksud extension kernel-tuner forget --path P  # unlock and stop reapplying
ksud extension kernel-tuner reset            # drop every lock and saved value
ksud extension kernel-tuner apply-saved
```

`set` defines the complete state of a node: without `--lock` an existing
lock is released, and without `--save` the node leaves the boot set.

Saved values live in `/data/adb/ksu/.kernel_tuner.json` and are reapplied at
**boot-completed**, never in safe mode. A bad value can always be undone from
the manager, or by booting into safe mode and running `reset`.

On a kernel without the extension, `probe` reports `"supported": false`.
Values are then written directly to the file, and `--lock` is refused.

## Discovered sources

All sources are optional; whatever the device lacks is skipped.

- `cpu`: `/sys/devices/system/cpu/cpufreq/policy*`: governor, min/max
  frequency (choice list when `scaling_available_frequencies` exists,
  otherwise bounded by `cpuinfo_min/max_freq`).
- `gpu` / `devfreq`: every `/sys/class/devfreq/*` device (Adreno kgsl,
  Mali, bus/UFS scaling), plus Exynos/MediaTek `/sys/kernel/gpu`.
- `memory`: `vm.swappiness`, `vfs_cache_pressure`, dirty ratios and
  intervals, `page-cluster`, `watermark_scale_factor`, `min_free_kbytes`,
  `extra_free_kbytes`. ZRAM size and algorithm are shown read-only because
  changing them requires a reset of the device.
- `io`: per physical block device: scheduler, `read_ahead_kb`,
  `nr_requests`, `iostats`, `add_random`, `rq_affinity`.
- `net`: TCP congestion control, `tcp_ecn`, `tcp_fastopen`.
- `sched`: `sched_util_clamp_min/max`, `sched_energy_aware`, and others.

Thermal zone modes are deliberately not offered.
