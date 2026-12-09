//! Kernel manager: writes, locks and persists runtime kernel tunables.
//!
//! Writes go through the `kernel_tuner` extension when the kernel has it,
//! which is also what makes locks possible. On a kernel without it the
//! value is written straight to the file and locks are reported as
//! unavailable, so the manager stays usable on any KernelSU kernel.
//!
//! Saved values live in `.kernel_tuner.json` and are replayed at
//! boot-completed (never in safe mode), late enough that a bad value can
//! still be undone from the manager.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::defs;
use crate::extension_id::ExtensionId;
use crate::kernel_tuner_probe::{Prober, is_allowed_path};
use crate::ksu_uapi;
use crate::ksucalls::extension_io_errno;

const CONFIG_PATH: &str = const_format::concatcp!(defs::WORKING_DIR, ".kernel_tuner.json");

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct TunerConfig {
    #[serde(default)]
    entries: Vec<SavedEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct SavedEntry {
    path: String,
    value: String,
    #[serde(default)]
    lock: bool,
}

#[derive(Debug, Serialize)]
struct LockView {
    path: String,
    value: String,
    blocked: u64,
}

#[derive(Debug, Serialize)]
struct StatusView {
    /// The kernel has the extension; false means plain writes, no locks.
    supported: bool,
    hooked: bool,
    locks: u32,
    capacity: u32,
    blocked: u64,
}

const fn empty_cmd(op: u32) -> ksu_uapi::ksu_tuner_cmd {
    ksu_uapi::ksu_tuner_cmd {
        op,
        flags: 0,
        index: 0,
        count: 0,
        blocked: 0,
        path: [0; ksu_uapi::KSU_TUNER_PATH_MAX as usize],
        value: [0; ksu_uapi::KSU_TUNER_VALUE_MAX as usize],
    }
}

fn copy_into(dst: &mut [std::os::raw::c_char], src: &str, what: &str) -> Result<()> {
    if src.len() >= dst.len() || src.as_bytes().contains(&0) {
        bail!(
            "{what} must be shorter than {} bytes and contain no NUL",
            dst.len()
        );
    }
    for (d, s) in dst.iter_mut().zip(src.bytes()) {
        *d = s as _;
    }
    Ok(())
}

fn c_str(src: &[std::os::raw::c_char]) -> String {
    let bytes: Vec<u8> = src
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c.to_ne_bytes()[0])
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn io(cmd: &mut ksu_uapi::ksu_tuner_cmd) -> std::io::Result<i32> {
    // SAFETY: cmd has the ksu_tuner_cmd layout the kernel_tuner handler expects
    // and stays alive for the duration of the ioctl.
    unsafe { extension_io_errno(ExtensionId::KernelTuner as u32, std::ptr::from_mut(cmd)) }
}

fn kernel_status() -> Option<StatusView> {
    let mut cmd = empty_cmd(ksu_uapi::KSU_TUNER_IO_STATS);
    io(&mut cmd).ok()?;
    Some(StatusView {
        supported: true,
        hooked: cmd.flags & ksu_uapi::KSU_TUNER_STAT_HOOKED != 0,
        locks: cmd.count,
        capacity: cmd.index,
        blocked: cmd.blocked,
    })
}

fn kernel_locks() -> Vec<LockView> {
    let mut out = Vec::new();
    for index in 0..ksu_uapi::KSU_TUNER_MAX_LOCKS {
        let mut cmd = empty_cmd(ksu_uapi::KSU_TUNER_IO_LIST);
        cmd.index = index;
        if io(&mut cmd).is_err() {
            break;
        }
        out.push(LockView {
            path: c_str(&cmd.path),
            value: c_str(&cmd.value),
            blocked: cmd.blocked,
        });
    }
    out
}

fn load() -> Result<TunerConfig> {
    let path = Path::new(CONFIG_PATH);
    if !path.exists() {
        return Ok(TunerConfig::default());
    }
    let text = fs::read_to_string(path).context("failed to read kernel tuner config")?;
    serde_json::from_str(&text).context("failed to parse kernel tuner config")
}

fn save(config: &TunerConfig) -> Result<()> {
    fs::create_dir_all(Path::new(defs::WORKING_DIR))?;
    let text = serde_json::to_string_pretty(config)?;
    let mut temp = tempfile::NamedTempFile::new_in(defs::WORKING_DIR)?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(CONFIG_PATH)
        .context("failed to persist kernel tuner config")?;
    Ok(())
}

fn validate(path: &str, value: &str) -> Result<()> {
    if !is_allowed_path(path) {
        bail!("only /sys/ and /proc/sys/ paths are accepted: {path}");
    }
    if value.is_empty() || value.contains('\n') {
        bail!("value must be a single non-empty line");
    }
    Ok(())
}

/// Write `value` and lock or unlock the node, without touching the saved set.
fn apply_one(path: &str, value: &str, lock: bool, supported: bool) -> Result<()> {
    validate(path, value)?;

    if !supported {
        if lock {
            bail!("this kernel has no kernel_tuner extension, locks are unavailable");
        }
        fs::write(path, value).with_context(|| format!("failed to write {path}"))?;
        return Ok(());
    }

    let mut cmd = empty_cmd(ksu_uapi::KSU_TUNER_IO_WRITE);
    copy_into(&mut cmd.path, path, "path")?;
    copy_into(&mut cmd.value, value, "value")?;
    if lock {
        cmd.flags = ksu_uapi::KSU_TUNER_FLAG_LOCK;
    }
    io(&mut cmd).with_context(|| format!("failed to write {path}"))?;

    if !lock {
        unlock_quiet(path)?;
    }
    Ok(())
}

fn unlock_quiet(path: &str) -> Result<()> {
    let mut cmd = empty_cmd(ksu_uapi::KSU_TUNER_IO_UNLOCK);
    copy_into(&mut cmd.path, path, "path")?;
    match io(&mut cmd) {
        Ok(_) => Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => Ok(()),
        Err(e) => Err(e).with_context(|| format!("failed to unlock {path}")),
    }
}

/// Bring `path` to the requested state: value written, lock on or off, and
/// kept in (or dropped from) the boot set.
pub fn set(path: &str, value: &str, lock: bool, persist: bool) -> Result<()> {
    let supported = kernel_status().is_some();
    apply_one(path, value, lock, supported)?;

    let mut config = load()?;
    config.entries.retain(|e| e.path != path);
    if persist {
        config.entries.push(SavedEntry {
            path: path.to_string(),
            value: value.to_string(),
            lock,
        });
    }
    save(&config)
}

pub fn unlock(path: &str) -> Result<()> {
    if !is_allowed_path(path) {
        bail!("only /sys/ and /proc/sys/ paths are accepted: {path}");
    }
    if kernel_status().is_none() {
        bail!("this kernel has no kernel_tuner extension");
    }
    unlock_quiet(path)?;
    let mut config = load()?;
    for entry in config.entries.iter_mut().filter(|e| e.path == path) {
        entry.lock = false;
    }
    save(&config)
}

/// Drop `path` from the boot set and release its lock.
pub fn forget(path: &str) -> Result<()> {
    if kernel_status().is_some() && is_allowed_path(path) {
        unlock_quiet(path)?;
    }
    let mut config = load()?;
    config.entries.retain(|e| e.path != path);
    save(&config)
}

/// Release every lock and forget every saved value. Values already written
/// stay until the next reboot.
pub fn reset() -> Result<()> {
    if kernel_status().is_some() {
        let mut cmd = empty_cmd(ksu_uapi::KSU_TUNER_IO_CLEAR);
        io(&mut cmd).context("failed to clear kernel tuner locks")?;
    }
    match fs::remove_file(CONFIG_PATH) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).context("failed to remove kernel tuner config"),
    }
}

pub fn print_status() -> Result<()> {
    let status = kernel_status().unwrap_or(StatusView {
        supported: false,
        hooked: false,
        locks: 0,
        capacity: 0,
        blocked: 0,
    });
    println!("{}", serde_json::to_string(&status)?);
    Ok(())
}

pub fn print_locks() -> Result<()> {
    println!("{}", serde_json::to_string(&kernel_locks())?);
    Ok(())
}

#[derive(Serialize)]
struct ProbeView<'a> {
    supported: bool,
    hooked: bool,
    blocked: u64,
    capacity: u32,
    groups: &'a [crate::kernel_tuner_probe::Group],
}

/// Every tunable the device exposes, with lock and boot state, as JSON.
pub fn print_probe() -> Result<()> {
    let status = kernel_status();
    let locks = if status.is_some() {
        kernel_locks()
    } else {
        Vec::new()
    };
    let config = load().unwrap_or_default();

    let mut groups = Prober::new("/").probe();
    for tunable in groups.iter_mut().flat_map(|g| g.tunables.iter_mut()) {
        tunable.locked = locks.iter().any(|l| l.path == tunable.path);
        tunable.saved = config.entries.iter().any(|e| e.path == tunable.path);
    }

    let view = ProbeView {
        supported: status.is_some(),
        hooked: status.as_ref().is_some_and(|s| s.hooked),
        blocked: status.as_ref().map_or(0, |s| s.blocked),
        capacity: status.as_ref().map_or(0, |s| s.capacity),
        groups: &groups,
    };
    println!("{}", serde_json::to_string(&view)?);
    Ok(())
}

/// Replay the boot set. Called at boot-completed; each entry is applied on
/// its own so one stale path (a renamed node after a kernel update) does
/// not stop the rest.
pub fn apply_saved() -> Result<()> {
    let config = load()?;
    if config.entries.is_empty() {
        return Ok(());
    }
    let supported = kernel_status().is_some();
    let mut applied = 0usize;
    for entry in &config.entries {
        match apply_one(
            &entry.path,
            &entry.value,
            entry.lock && supported,
            supported,
        ) {
            Ok(()) => applied += 1,
            Err(e) => log::warn!("kernel_tuner: {}: {e:#}", entry.path),
        }
    }
    log::info!(
        "kernel_tuner: restored {applied}/{} saved values",
        config.entries.len()
    );
    Ok(())
}
