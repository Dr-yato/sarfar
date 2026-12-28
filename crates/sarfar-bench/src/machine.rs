//! Where the suite ran: the machine, its load, the commit, and the date.
//! The parsers are pure so they can be tested; the `describe_*` and `read_*`
//! functions read the live system and fall back to `unknown`.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::report::{Git, Machine};

/// The first `model name` of `/proc/cpuinfo`.
pub fn cpu_model(cpuinfo: &str) -> Option<String> {
    cpuinfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "model name").then(|| value.trim().to_string())
    })
}

/// `PRETTY_NAME` of `/etc/os-release`, without its quotes.
pub fn os_pretty_name(os_release: &str) -> Option<String> {
    os_release.lines().find_map(|line| {
        let value = line.strip_prefix("PRETTY_NAME=")?;
        Some(value.trim().trim_matches('"').to_string())
    })
}

/// The 1, 5, and 15 minute load averages of `/proc/loadavg`.
pub fn parse_loadavg(text: &str) -> Option<[f64; 3]> {
    let mut fields = text.split_whitespace().map(str::parse::<f64>);
    Some([
        fields.next()?.ok()?,
        fields.next()?.ok()?,
        fields.next()?.ok()?,
    ])
}

/// The paths of `git status --porcelain` (a rename gives its new path).
pub fn changed_paths(porcelain: &str) -> Vec<String> {
    porcelain
        .lines()
        .filter_map(|line| line.get(3..))
        .map(|path| match path.split_once(" -> ") {
            Some((_, new)) => new.to_string(),
            None => path.to_string(),
        })
        .collect()
}

/// Seconds since the Unix epoch as `YYYY-MM-DDTHH:MM:SSZ`, in UTC.
pub fn utc_timestamp(unix_seconds: u64) -> String {
    let days = unix_seconds / 86_400;
    let rest = unix_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// The proleptic Gregorian date `days` after 1970-01-01, by Howard
/// Hinnant's `civil_from_days`, for days on or after the epoch.
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// The load average now, where `/proc/loadavg` exists.
pub fn read_loadavg() -> Option<[f64; 3]> {
    parse_loadavg(&fs::read_to_string("/proc/loadavg").ok()?)
}

/// This machine, as far as it can be read without extra tools.
pub fn describe_machine() -> Machine {
    let cpu = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|text| cpu_model(&text))
        .unwrap_or_else(|| "unknown CPU".into());
    let logical_cpus = std::thread::available_parallelism().map_or(0, |n| n.get());
    let os = fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| os_pretty_name(&text))
        .unwrap_or_else(|| std::env::consts::OS.into());
    let kernel = match (
        fs::read_to_string("/proc/sys/kernel/ostype"),
        fs::read_to_string("/proc/sys/kernel/osrelease"),
    ) {
        (Ok(name), Ok(release)) => format!("{} {}", name.trim(), release.trim()),
        _ => "unknown kernel".into(),
    };
    Machine {
        cpu,
        logical_cpus,
        os,
        kernel,
    }
}

/// The commit at `root` and what differs from it.
pub fn git_info(root: &Path) -> Git {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let commit = git(&["rev-parse", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".into());
    let changed = git(&["status", "--porcelain=v1", "--untracked-files=all"])
        .map(|s| changed_paths(&s))
        .unwrap_or_default();
    Git {
        commit,
        dirty: !changed.is_empty(),
        changed,
    }
}

/// Whether a `python3 --version` line, `Python 3.13.18`, is of Python 3.10 or
/// later, which `bench/python/match.py` needs for its `match`.
pub fn python_is_new_enough(version: &str) -> bool {
    let mut numbers = version
        .strip_prefix("Python ")
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse::<u32>().ok());
    numbers.next().flatten() == Some(3) && numbers.next().flatten() >= Some(10)
}
