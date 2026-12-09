//! Discovery of runtime kernel tunables for the kernel manager.
//!
//! Everything here only reads files, relative to a root directory so the
//! scan can be exercised against a fake sysfs/procfs tree in tests. Nothing
//! is device-specific: each source is probed and silently skipped when its
//! files are absent, which is what keeps one manager build usable on any
//! kernel (Qualcomm, Exynos, MediaTek, GKI or not).

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

/// How the manager should edit a tunable.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// One of `options`.
    Choice,
    /// An integer, optionally bounded by `min`/`max`.
    Int,
    /// Read-only information.
    Info,
}

#[derive(Debug, Clone, Serialize)]
pub struct Tunable {
    /// Absolute path on the device; also the key for locks and saved values.
    pub path: String,
    /// File name, used by the manager to pick a localised label.
    pub name: String,
    pub kind: Kind,
    pub value: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    /// Hint for formatting: "khz", "hz", "kb", "" ...
    #[serde(skip_serializing_if = "str::is_empty")]
    pub unit: &'static str,
    pub locked: bool,
    pub saved: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    /// cpu, gpu, devfreq, memory, io, net, sched
    pub category: &'static str,
    /// Device-specific part of the title, e.g. "policy4 · cpu4-6".
    pub label: String,
    pub tunables: Vec<Tunable>,
}

pub struct Prober {
    root: PathBuf,
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// Parse `[mq-deadline] kyber none` style files: (selected, options).
pub fn parse_bracketed(raw: &str) -> (String, Vec<String>) {
    let mut selected = String::new();
    let mut options = Vec::new();
    for word in raw.split_whitespace() {
        if let Some(inner) = word.strip_prefix('[').and_then(|w| w.strip_suffix(']')) {
            selected = inner.to_string();
            options.push(inner.to_string());
        } else {
            options.push(word.to_string());
        }
    }
    (selected, options)
}

/// Split a whitespace list, dropping duplicates, keeping order.
pub fn parse_list(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in raw.split_whitespace() {
        if !out.iter().any(|w| w == word) {
            out.push(word.to_string());
        }
    }
    out
}

/// Numeric frequency list, sorted ascending; non-numeric entries dropped.
pub fn parse_freqs(raw: &str) -> Vec<String> {
    let mut freqs: Vec<u64> = raw
        .split_whitespace()
        // `available_frequencies` lists in some kernels are "freq:..." pairs
        .filter_map(|w| w.split(':').next()?.parse().ok())
        .collect();
    freqs.sort_unstable();
    freqs.dedup();
    freqs.into_iter().map(|f| f.to_string()).collect()
}

impl Prober {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn at(&self, device_path: &str) -> PathBuf {
        self.root.join(device_path.trim_start_matches('/'))
    }

    fn read(&self, device_path: &str) -> Option<String> {
        read_trimmed(&self.at(device_path))
    }

    fn exists(&self, device_path: &str) -> bool {
        self.at(device_path).is_file()
    }

    /// Sorted names of the entries in a device directory.
    fn list_dir(&self, device_dir: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.at(device_dir)) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort_by_cached_key(|n| natural_key(n));
        names
    }

    fn tunable(path: String, kind: Kind, value: String, unit: &'static str) -> Tunable {
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        Tunable {
            path,
            name,
            kind,
            value,
            options: Vec::new(),
            min: None,
            max: None,
            unit,
            locked: false,
            saved: false,
        }
    }

    fn choice(&self, path: &str, options: Vec<String>, unit: &'static str) -> Option<Tunable> {
        let value = self.read(path)?;
        if options.is_empty() {
            // Without a list of valid values nothing safe can be offered.
            return Some(Self::tunable(path.to_string(), Kind::Info, value, unit));
        }
        let mut t = Self::tunable(path.to_string(), Kind::Choice, value, unit);
        t.options = options;
        Some(t)
    }

    /// A choice backed by a bracketed file such as `queue/scheduler`.
    fn bracketed(&self, path: &str) -> Option<Tunable> {
        let raw = self.read(path)?;
        let (selected, options) = parse_bracketed(&raw);
        if options.is_empty() {
            return None;
        }
        let mut t = Self::tunable(path.to_string(), Kind::Choice, selected, "");
        t.options = options;
        Some(t)
    }

    fn int(
        &self,
        path: &str,
        min: Option<i64>,
        max: Option<i64>,
        unit: &'static str,
    ) -> Option<Tunable> {
        let value = self.read(path)?;
        value.parse::<i64>().ok()?;
        let mut t = Self::tunable(path.to_string(), Kind::Int, value, unit);
        t.min = min;
        t.max = max;
        Some(t)
    }

    fn info(&self, path: &str, unit: &'static str) -> Option<Tunable> {
        let value = self.read(path)?;
        Some(Self::tunable(path.to_string(), Kind::Info, value, unit))
    }

    /// Frequency knob: a choice when the driver lists its steps, otherwise a
    /// bounded integer.
    fn freq(
        &self,
        path: &str,
        steps: &[String],
        min: Option<i64>,
        max: Option<i64>,
        unit: &'static str,
    ) -> Option<Tunable> {
        if steps.is_empty() {
            self.int(path, min, max, unit)
        } else {
            self.choice(path, steps.to_vec(), unit)
        }
    }

    pub fn probe(&self) -> Vec<Group> {
        let mut groups = Vec::new();
        groups.extend(self.cpu());
        groups.extend(self.gpu_mali_sysfs());
        groups.extend(self.devfreq());
        groups.push(self.memory());
        groups.extend(self.io());
        groups.push(self.net());
        groups.push(self.sched());
        groups.retain(|g| !g.tunables.is_empty());
        groups
    }

    fn cpu(&self) -> Vec<Group> {
        const BASE: &str = "/sys/devices/system/cpu/cpufreq";
        let mut groups = Vec::new();
        for policy in self.list_dir(BASE) {
            if !policy.starts_with("policy") {
                continue;
            }
            let dir = format!("{BASE}/{policy}");
            let cpus = compress_cpu_list(
                &self
                    .read(&format!("{dir}/related_cpus"))
                    .unwrap_or_default(),
            );
            let steps = parse_freqs(
                &self
                    .read(&format!("{dir}/scaling_available_frequencies"))
                    .unwrap_or_default(),
            );
            let hw_min = self
                .read(&format!("{dir}/cpuinfo_min_freq"))
                .and_then(|v| v.parse().ok());
            let hw_max = self
                .read(&format!("{dir}/cpuinfo_max_freq"))
                .and_then(|v| v.parse().ok());
            let governors = parse_list(
                &self
                    .read(&format!("{dir}/scaling_available_governors"))
                    .unwrap_or_default(),
            );

            let mut tunables = Vec::new();
            tunables.extend(self.info(&format!("{dir}/scaling_cur_freq"), "khz"));
            tunables.extend(self.choice(&format!("{dir}/scaling_governor"), governors, ""));
            tunables.extend(self.freq(
                &format!("{dir}/scaling_max_freq"),
                &steps,
                hw_min,
                hw_max,
                "khz",
            ));
            tunables.extend(self.freq(
                &format!("{dir}/scaling_min_freq"),
                &steps,
                hw_min,
                hw_max,
                "khz",
            ));

            let label = if cpus.is_empty() {
                policy
            } else {
                format!("{policy} · cpu{cpus}")
            };
            groups.push(Group {
                category: "cpu",
                label,
                tunables,
            });
        }
        groups
    }

    /// Exynos/MediaTek Mali drivers expose their own knobs under /sys/kernel/gpu.
    fn gpu_mali_sysfs(&self) -> Option<Group> {
        const DIR: &str = "/sys/kernel/gpu";
        if !self.exists(&format!("{DIR}/gpu_max_clock")) {
            return None;
        }
        let steps = parse_freqs(
            &self
                .read(&format!("{DIR}/gpu_freq_table"))
                .unwrap_or_default(),
        );
        let governors = parse_list(
            &self
                .read(&format!("{DIR}/gpu_available_governor"))
                .unwrap_or_default(),
        );

        let mut tunables = Vec::new();
        tunables.extend(self.info(&format!("{DIR}/gpu_clock"), "khz"));
        tunables.extend(self.info(&format!("{DIR}/gpu_busy"), ""));
        tunables.extend(self.choice(&format!("{DIR}/gpu_governor"), governors, ""));
        tunables.extend(self.freq(&format!("{DIR}/gpu_max_clock"), &steps, None, None, "khz"));
        tunables.extend(self.freq(&format!("{DIR}/gpu_min_clock"), &steps, None, None, "khz"));
        Some(Group {
            category: "gpu",
            label: "mali".to_string(),
            tunables,
        })
    }

    /// Every devfreq device: the GPU on Adreno and most Mali kernels, plus
    /// memory bus, UFS and DSP scaling.
    fn devfreq(&self) -> Vec<Group> {
        const BASE: &str = "/sys/class/devfreq";
        let mut groups = Vec::new();
        for dev in self.list_dir(BASE) {
            let dir = format!("{BASE}/{dev}");
            if !self.exists(&format!("{dir}/governor")) {
                continue;
            }
            let steps = parse_freqs(
                &self
                    .read(&format!("{dir}/available_frequencies"))
                    .unwrap_or_default(),
            );
            let governors = parse_list(
                &self
                    .read(&format!("{dir}/available_governors"))
                    .unwrap_or_default(),
            );

            let mut tunables = Vec::new();
            tunables.extend(self.info(&format!("{dir}/cur_freq"), "hz"));
            tunables.extend(self.choice(&format!("{dir}/governor"), governors, ""));
            tunables.extend(self.freq(&format!("{dir}/max_freq"), &steps, None, None, "hz"));
            tunables.extend(self.freq(&format!("{dir}/min_freq"), &steps, None, None, "hz"));

            groups.push(Group {
                category: if is_gpu_name(&dev) { "gpu" } else { "devfreq" },
                label: dev,
                tunables,
            });
        }
        // GPU first, then the rest, each keeping natural order.
        groups.sort_by_key(|g| g.category != "gpu");
        groups
    }

    fn memory(&self) -> Group {
        const VM: &str = "/proc/sys/vm";
        let mut tunables = Vec::new();
        // 200 is accepted since 5.8; older kernels clamp to 100 and reject more.
        tunables.extend(self.int(&format!("{VM}/swappiness"), Some(0), Some(200), ""));
        tunables.extend(self.int(&format!("{VM}/vfs_cache_pressure"), Some(0), Some(1000), ""));
        tunables.extend(self.int(&format!("{VM}/dirty_ratio"), Some(0), Some(100), "%"));
        tunables.extend(self.int(
            &format!("{VM}/dirty_background_ratio"),
            Some(0),
            Some(100),
            "%",
        ));
        tunables.extend(self.int(&format!("{VM}/dirty_expire_centisecs"), Some(0), None, "cs"));
        tunables.extend(self.int(
            &format!("{VM}/dirty_writeback_centisecs"),
            Some(0),
            None,
            "cs",
        ));
        tunables.extend(self.int(&format!("{VM}/page-cluster"), Some(0), Some(10), ""));
        tunables.extend(self.int(
            &format!("{VM}/watermark_scale_factor"),
            Some(1),
            Some(3000),
            "",
        ));
        tunables.extend(self.int(&format!("{VM}/min_free_kbytes"), Some(0), None, "kb"));
        tunables.extend(self.int(&format!("{VM}/extra_free_kbytes"), Some(0), None, "kb"));
        // zram can only be reconfigured after a reset, so it is shown, not edited.
        tunables.extend(self.info("/sys/block/zram0/disksize", "b"));
        if let Some(raw) = self.read("/sys/block/zram0/comp_algorithm") {
            let (selected, _) = parse_bracketed(&raw);
            let mut t = Self::tunable(
                "/sys/block/zram0/comp_algorithm".to_string(),
                Kind::Info,
                selected,
                "",
            );
            t.name = "comp_algorithm".to_string();
            tunables.push(t);
        }
        Group {
            category: "memory",
            label: String::new(),
            tunables,
        }
    }

    fn io(&self) -> Vec<Group> {
        const BASE: &str = "/sys/block";
        let mut groups = Vec::new();
        for dev in self.list_dir(BASE) {
            if !is_physical_block(&dev) {
                continue;
            }
            let q = format!("{BASE}/{dev}/queue");
            let mut tunables = Vec::new();
            tunables.extend(self.bracketed(&format!("{q}/scheduler")));
            tunables.extend(self.int(&format!("{q}/read_ahead_kb"), Some(0), Some(16384), "kb"));
            tunables.extend(self.int(&format!("{q}/nr_requests"), Some(4), Some(8192), ""));
            tunables.extend(self.choice(&format!("{q}/iostats"), bool_options(), ""));
            tunables.extend(self.choice(&format!("{q}/add_random"), bool_options(), ""));
            tunables.extend(self.choice(
                &format!("{q}/rq_affinity"),
                vec!["0".into(), "1".into(), "2".into()],
                "",
            ));
            groups.push(Group {
                category: "io",
                label: dev,
                tunables,
            });
        }
        groups
    }

    fn net(&self) -> Group {
        const V4: &str = "/proc/sys/net/ipv4";
        let algos = parse_list(
            &self
                .read(&format!("{V4}/tcp_available_congestion_control"))
                .unwrap_or_default(),
        );
        let mut tunables = Vec::new();
        tunables.extend(self.choice(&format!("{V4}/tcp_congestion_control"), algos, ""));
        tunables.extend(self.choice(
            &format!("{V4}/tcp_ecn"),
            vec!["0".into(), "1".into(), "2".into()],
            "",
        ));
        tunables.extend(self.int(&format!("{V4}/tcp_fastopen"), Some(0), Some(0x7ff), ""));
        Group {
            category: "net",
            label: String::new(),
            tunables,
        }
    }

    fn sched(&self) -> Group {
        const K: &str = "/proc/sys/kernel";
        let mut tunables = Vec::new();
        tunables.extend(self.int(
            &format!("{K}/sched_util_clamp_min"),
            Some(0),
            Some(1024),
            "",
        ));
        tunables.extend(self.int(
            &format!("{K}/sched_util_clamp_max"),
            Some(0),
            Some(1024),
            "",
        ));
        tunables.extend(self.choice(&format!("{K}/sched_energy_aware"), bool_options(), ""));
        tunables.extend(self.choice(&format!("{K}/sched_child_runs_first"), bool_options(), ""));
        tunables.extend(self.choice(&format!("{K}/sched_schedstats"), bool_options(), ""));
        Group {
            category: "sched",
            label: String::new(),
            tunables,
        }
    }
}

fn bool_options() -> Vec<String> {
    vec!["0".into(), "1".into()]
}

fn is_gpu_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["gpu", "kgsl", "mali", "3d0", "g3d", "pvr", "sgx"]
        .iter()
        .any(|k| n.contains(k))
}

/// Real storage: skip virtual and stacked devices.
fn is_physical_block(name: &str) -> bool {
    !["loop", "ram", "zram", "dm-", "md", "nbd", "vd"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// Sort key that orders "policy10" after "policy4".
fn natural_key(s: &str) -> (String, u64) {
    let digits: String = s.chars().rev().take_while(char::is_ascii_digit).collect();
    let prefix_len = s.len() - digits.len();
    let num = digits
        .chars()
        .rev()
        .collect::<String>()
        .parse()
        .unwrap_or(0);
    (s[..prefix_len].to_string(), num)
}

/// "4 5 6" -> "4-6", "0 1 2 3 7" -> "0-3,7".
pub fn compress_cpu_list(raw: &str) -> String {
    let mut cpus: Vec<u32> = raw
        .split_whitespace()
        .filter_map(|c| c.parse().ok())
        .collect();
    if cpus.is_empty() {
        // Some kernels already print a range list.
        return raw.trim().to_string();
    }
    cpus.sort_unstable();
    cpus.dedup();
    let mut parts = Vec::new();
    let mut start = cpus[0];
    let mut prev = cpus[0];
    for &c in &cpus[1..] {
        if c == prev + 1 {
            prev = c;
            continue;
        }
        parts.push(range(start, prev));
        start = c;
        prev = c;
    }
    parts.push(range(start, prev));
    parts.join(",")
}

fn range(a: u32, b: u32) -> String {
    if a == b {
        a.to_string()
    } else {
        format!("{a}-{b}")
    }
}

/// The paths the tuner accepts: sysfs and sysctl, with no `..` component.
/// Mirrors the kernel's own check so the fallback write (kernels without
/// the extension) cannot be pointed at arbitrary files either.
pub fn is_allowed_path(path: &str) -> bool {
    (path.starts_with("/sys/") || path.starts_with("/proc/sys/"))
        && !path.split('/').any(|c| c == "..")
        && !path.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, path: &str, content: &str) {
        let p = root.join(path.trim_start_matches('/'));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    #[test]
    fn bracketed_and_lists() {
        assert_eq!(
            parse_bracketed("mq-deadline [kyber] none\n"),
            (
                "kyber".to_string(),
                vec!["mq-deadline".into(), "kyber".into(), "none".into()]
            )
        );
        assert_eq!(
            parse_freqs("1800000 300000 300000 abc 960000"),
            vec!["300000", "960000", "1800000"]
        );
        assert_eq!(compress_cpu_list("0 1 2 3 7"), "0-3,7");
        assert_eq!(compress_cpu_list("4 5 6\n"), "4-6");
        assert_eq!(compress_cpu_list("0-3"), "0-3");
    }

    #[test]
    fn path_filter() {
        assert!(is_allowed_path(
            "/sys/devices/system/cpu/cpufreq/policy0/scaling_governor"
        ));
        assert!(is_allowed_path("/proc/sys/vm/swappiness"));
        assert!(!is_allowed_path("/proc/sys/../1/environ"));
        assert!(!is_allowed_path("/data/adb/ksu/x"));
        assert!(!is_allowed_path("/proc/self/mem"));
        assert!(is_allowed_path("/sys/class/devfreq/x..y/governor"));
    }

    #[test]
    fn probes_fake_tree() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        let p = "/sys/devices/system/cpu/cpufreq/policy4";
        put(r, &format!("{p}/related_cpus"), "4 5 6\n");
        put(
            r,
            &format!("{p}/scaling_available_governors"),
            "schedutil performance powersave\n",
        );
        put(r, &format!("{p}/scaling_governor"), "schedutil\n");
        put(
            r,
            &format!("{p}/scaling_available_frequencies"),
            "710400 2419200 1497600\n",
        );
        put(r, &format!("{p}/scaling_max_freq"), "2419200\n");
        put(r, &format!("{p}/scaling_min_freq"), "710400\n");
        put(
            r,
            "/sys/devices/system/cpu/cpufreq/policy0/related_cpus",
            "0 1 2 3\n",
        );
        put(
            r,
            "/sys/devices/system/cpu/cpufreq/policy0/scaling_governor",
            "walt\n",
        );
        put(
            r,
            "/sys/devices/system/cpu/cpufreq/policy0/scaling_available_governors",
            "walt performance\n",
        );
        put(
            r,
            "/sys/devices/system/cpu/cpufreq/policy0/cpuinfo_min_freq",
            "300000\n",
        );
        put(
            r,
            "/sys/devices/system/cpu/cpufreq/policy0/cpuinfo_max_freq",
            "1800000\n",
        );
        put(
            r,
            "/sys/devices/system/cpu/cpufreq/policy0/scaling_max_freq",
            "1800000\n",
        );
        put(
            r,
            "/sys/class/devfreq/3d00000.qcom,kgsl-3d0/governor",
            "msm-adreno-tz\n",
        );
        put(
            r,
            "/sys/class/devfreq/3d00000.qcom,kgsl-3d0/available_governors",
            "msm-adreno-tz performance\n",
        );
        put(
            r,
            "/sys/class/devfreq/soc:qcom,cpu-llcc-ddr-bw/governor",
            "bw_hwmon\n",
        );
        put(r, "/proc/sys/vm/swappiness", "100\n");
        put(
            r,
            "/sys/block/sda/queue/scheduler",
            "[mq-deadline] kyber none\n",
        );
        put(r, "/sys/block/sda/queue/read_ahead_kb", "128\n");
        put(r, "/sys/block/loop0/queue/scheduler", "[none]\n");
        put(
            r,
            "/proc/sys/net/ipv4/tcp_available_congestion_control",
            "reno cubic bbr\n",
        );
        put(r, "/proc/sys/net/ipv4/tcp_congestion_control", "cubic\n");

        let groups = Prober::new(r).probe();
        let labels: Vec<_> = groups
            .iter()
            .map(|g| (g.category, g.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            vec![
                ("cpu", "policy0 · cpu0-3"),
                ("cpu", "policy4 · cpu4-6"),
                ("gpu", "3d00000.qcom,kgsl-3d0"),
                ("devfreq", "soc:qcom,cpu-llcc-ddr-bw"),
                ("memory", ""),
                ("io", "sda"),
                ("net", ""),
            ]
        );

        let p0 = &groups[0].tunables;
        let max = p0.iter().find(|t| t.name == "scaling_max_freq").unwrap();
        assert_eq!(max.kind, Kind::Int);
        assert_eq!((max.min, max.max), (Some(300_000), Some(1_800_000)));

        let p4 = &groups[1].tunables;
        let max = p4.iter().find(|t| t.name == "scaling_max_freq").unwrap();
        assert_eq!(max.kind, Kind::Choice);
        assert_eq!(max.options, vec!["710400", "1497600", "2419200"]);

        let sched = &groups[5].tunables[0];
        assert_eq!(
            (sched.value.as_str(), sched.options.len()),
            ("mq-deadline", 3)
        );
        assert_eq!(groups[6].tunables[0].value, "cubic");
    }
}
