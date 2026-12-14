//! Each Apple command owns its observation arguments; this module bounds execution and collects diagnostics.
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};
pub(crate) mod df;
pub(crate) mod footprint;
pub(crate) mod fs_usage;
pub(crate) mod ioreg;
mod iostat;
pub(crate) mod lsof;
pub(crate) mod names;
pub(crate) mod nettop;
pub(crate) mod notifyutil;
pub(crate) mod pmset;
pub(crate) mod powermetrics;
pub(crate) mod ps;
pub mod sample;
pub(crate) mod top;
pub(crate) mod vmmap;

/// The closed set of Apple CLIs doctor probes, shared with the CLI stand-in.
#[derive(Clone, Copy, clap::ValueEnum, agent_help::Help)]
pub enum Tool {
    /// The process table: every Process's CPU and resident memory, timed by doctor; found on PATH.
    Ps,
    /// Entitled process CPU, memory and energy-impact snapshots; found on PATH.
    Top,
    /// Per-process network counters; found on PATH.
    Nettop,
    /// Combined disk I/O (does not verify directional rates); found on PATH.
    Iostat,
    /// Directional block-storage byte counters, including virtual devices, and each GPU's utilization; found on PATH.
    Ioreg,
    /// Mounted local volumes' capacity and available space; found on PATH.
    Df,
    /// Entitled call-stack sampling; found on PATH.
    Sample,
    /// Entitled memory-region inspection; found on PATH.
    Vmmap,
    /// Entitled charged-memory inspection; found on PATH.
    Footprint,
    /// Power-source and energy status, and CPU speed limits; found on PATH.
    Pmset,
    /// macOS's thermal pressure level; found on PATH.
    Notifyutil,
    /// Component power; requires root and is otherwise skipped.
    Powermetrics,
    /// Filesystem activity; requires root and is otherwise skipped.
    FsUsage,
    /// Working directory, open files and numeric socket endpoints; found on PATH.
    Lsof,
    /// Reverse lookup through the macOS directory cache; found on PATH.
    Dscacheutil,
}
impl Tool {
    /// Every declared tool, derived from the enum rather than a second registry.
    pub fn all() -> &'static [Self] {
        <Self as clap::ValueEnum>::value_variants()
    }
    /// The executable spelling is the help table's snake_case identifier.
    pub fn name(self) -> &'static str {
        agent_help::Table::entry(&self).name
    }
    pub fn needs_root(self) -> bool {
        matches!(self, Self::Powermetrics | Self::FsUsage)
    }
    pub fn find(self) -> Option<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .map(|dir| dir.join(self.name()))
            .find(|path| {
                fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
    }
    /// Executes a bounded read against the current process (or host-wide counters).
    pub fn probe(self, path: PathBuf) -> Result<(), String> {
        let pid = std::process::id().to_string();
        let args = match self {
            Self::Ps => return ps::snapshot().map(|_| ()),
            Self::Top => top::args(&pid),
            Self::Nettop => nettop::args(&pid),
            Self::Iostat => iostat::args(&pid),
            Self::Ioreg => return ioreg::probe(path),
            Self::Df => df::args(),
            Self::Sample => sample::args(&pid),
            Self::Vmmap => vmmap::args(&pid),
            Self::Footprint => footprint::args(&pid),
            Self::Pmset => pmset::args(&pid),
            Self::Notifyutil => notifyutil::args(),
            Self::Powermetrics => powermetrics::args(&pid),
            Self::FsUsage => fs_usage::args(&pid, "1"),
            Self::Lsof => lsof::args(&pid),
            Self::Dscacheutil => names::args("127.0.0.1"),
        };
        run(Command::new(path).args(args), false).map(|_| ())
    }
}

/// Stand-ins use one JSON file per invocation, with call recording and failure injection.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StandIn {
    pub exit_code: i32,
    pub stderr: String,
    pub calls: Vec<Vec<String>>,
    pub delay_ms: u64,
    pub stdout: String,
    pub stdout_readings: Vec<String>,
    pub report: Option<String>,
}

/// Captures a measurement with bounded output and time; truncated reports are never parsed.
pub(crate) fn capture(tool: Tool, args: Vec<&str>) -> Result<String, String> {
    capture_window(tool, args, 0)
}

/// A windowed source gets the requested interval plus the usual collection allowance.
pub(crate) fn capture_window(tool: Tool, args: Vec<&str>, seconds: u64) -> Result<String, String> {
    let path = tool.find().ok_or("executable not found on PATH")?;
    execute(
        Command::new(path).args(args).env("LC_ALL", "C"),
        MEASUREMENT_LIMIT_MIB * 1024 * 1024,
        Duration::from_secs(seconds.saturating_add(MEASUREMENT_TIMEOUT_SECONDS)),
    )
    .and_then(|output| String::from_utf8(output.stdout).map_err(|_| "report is not UTF-8".into()))
}

/// Maximum report size; exceeding it skips the read rather than interpreting a partial report.
pub const MEASUREMENT_LIMIT_MIB: usize = 32;

/// Maximum time for each process-memory read, independent of doctor's smaller probes.
pub const MEASUREMENT_TIMEOUT_SECONDS: u64 = 30;

/// Maximum wall-clock duration of one Apple CLI capability check.
pub const PROBE_TIMEOUT_SECONDS: u64 = 8;

/// Time `now` allows past its Window for every read to finish, so the whole answer comes within `--seconds` plus this.
pub const NOW_COLLECTION_SECONDS: u64 = 5;

/// Time kept after the last read is stopped, to stop it and write the answer: on Studio64 at a
/// load of 190-390 with no idle CPU that took 0.13-0.31 s (sunfmin/control#1083).
pub const NOW_FINISH_MILLISECONDS: u64 = 500;

/// The instant by which this invocation must answer, with the allowance past the Window it was given; every later read is stopped there.
static ANSWER_BY: OnceLock<(Instant, u64)> = OnceLock::new();

/// Bounds every read for the rest of this invocation to `seconds` plus `allowance` from this
/// process's start, so no one read can spend the whole answer's time and a caller's clock, which
/// also counts a slow start on a crowded host, agrees with the bound.
pub(crate) fn answer_by(seconds: u64, allowance: u64) {
    let bound = Duration::from_secs(seconds.saturating_add(allowance))
        .saturating_sub(Duration::from_millis(NOW_FINISH_MILLISECONDS));
    let age = crate::direct::libproc::own_age().unwrap_or_default();
    let now = Instant::now();
    let _ = ANSWER_BY.set((
        now.checked_add(bound.saturating_sub(age)).unwrap_or(now),
        allowance,
    ));
}

/// Waits `duration`, or fails at once with the bound's reason when the answer's bound comes first.
pub(crate) fn wait_within_bound(duration: Duration) -> Result<(), String> {
    match ANSWER_BY.get() {
        Some((deadline, allowance))
            if deadline.saturating_duration_since(Instant::now()) < duration =>
        {
            Err(stopped_at_bound(*allowance))
        }
        _ => {
            thread::sleep(duration);
            Ok(())
        }
    }
}

fn stopped_at_bound(allowance: u64) -> String {
    format!("read stopped at this answer's bound of --seconds plus {allowance} seconds")
}

/// Bounds execution and diagnostics, retaining snapshot output only when requested.
fn run(command: &mut Command, capture: bool) -> Result<Vec<u8>, String> {
    execute(
        command,
        if capture { 64 * 1024 * 1024 } else { 0 },
        Duration::from_secs(PROBE_TIMEOUT_SECONDS),
    )
    .map(|output| output.stdout)
}

fn drain(mut pipe: impl std::io::Read, limit: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let mut captured = Vec::new();
    let mut overflow = false;
    let mut buf = [0; 4096];
    loop {
        let n = pipe.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let keep = n.min(limit.saturating_sub(captured.len()));
        captured.extend_from_slice(&buf[..keep]);
        overflow |= keep < n;
    }
    Ok((captured, overflow))
}

struct Captured {
    stdout: Vec<u8>,
    stderr: String,
}

fn execute(command: &mut Command, limit: usize, timeout: Duration) -> Result<Captured, String> {
    // A read cut short by the answer's deadline says so, rather than claiming its own limit passed.
    let bound = ANSWER_BY
        .get()
        .map(|(deadline, allowance)| {
            (
                deadline.saturating_duration_since(Instant::now()),
                *allowance,
            )
        })
        .filter(|(remaining, _)| *remaining < timeout);
    let timeout = bound.map_or(timeout, |(remaining, _)| remaining);
    let expired = || {
        if let Some((_, allowance)) = bound {
            stopped_at_bound(allowance)
        } else {
            format!("read exceeded {} seconds", timeout.as_secs_f64())
        }
    };
    if timeout.is_zero() {
        return Err(expired());
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stderr = child.stderr.take().ok_or("no diagnostic pipe")?;
    let stdout = child.stdout.take().ok_or("no observation pipe")?;
    let output_reader = thread::spawn(move || drain(stdout, limit));
    // Drain continuously: a verbose failure must not block the child before the deadline.
    let reader = thread::spawn(move || drain(stderr, 4096));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(expired());
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(e.to_string());
            }
        }
    };
    let (diagnostic, _) = reader
        .join()
        .map_err(|_| "diagnostic reader failed")?
        .map_err(|e| e.to_string())?;
    let diagnostic = String::from_utf8_lossy(&diagnostic);
    let (output, overflow) = output_reader
        .join()
        .map_err(|_| "observation reader failed")?
        .map_err(|e| e.to_string())?;
    match status {
        Ok(status) if status.success() => {
            if limit != 0 && overflow {
                return Err(format!("report exceeded {limit} bytes"));
            }
            Ok(Captured {
                stdout: output,
                stderr: diagnostic.into_owned(),
            })
        }
        Ok(status) => Err(format!("{status}: {diagnostic}")),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::execute;
    use std::{process::Command, time::Duration};

    #[test]
    fn a_report_past_its_limit_is_refused_and_one_at_it_is_read_whole() {
        let run = |limit| {
            execute(
                Command::new("/usr/bin/printf").arg("phys_footprint: 1 B"),
                limit,
                Duration::from_secs(5),
            )
        };
        let Err(refused) = run(18) else {
            panic!("a 19-byte report read under an 18-byte limit")
        };
        assert_eq!(refused, "report exceeded 18 bytes");
        assert_eq!(run(19).unwrap().stdout, b"phys_footprint: 1 B");
    }
}
