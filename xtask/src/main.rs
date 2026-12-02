// Cross-platform replacement for the old tools/measure.ps1 + perfprobe.ps1.
//
//   cargo xtask measure --scenario idle|cam|full --seconds 60 [--warmup 12] [--env K=V]... [--exe path] [--json out.json]
//   cargo xtask measure --attach <pid|process-name> --seconds 60 [--json out.json]
//   cargo xtask compare before.json after.json
//
// Units: CPU is % of one core (sysinfo diffs against the *actual* elapsed time
// between refreshes, not an assumed 1 s) and % of the machine (÷ logical cores,
// comparable to Task Manager / Activity Monitor). Memory is per-OS and labelled
// in the output - it is only comparable within the same OS.
//
// GPU probes are optional: when a probe is unavailable we print `n/a (reason)`
// instead of failing the run. Attached runs are labelled "indicative, different
// workload" because the target was not launched under a controlled scenario.

use std::collections::BTreeMap;
use std::io::BufRead;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const USAGE: &str = "\
usage:
  cargo xtask measure --scenario idle|cam|full --seconds 60 [--warmup 12] [--env K=V]... [--exe path] [--json out.json]
  cargo xtask measure --attach <pid|process-name> --seconds 60 [--json out.json]
  cargo xtask compare before.json after.json

scenarios: idle sets ARGON_NO_CAMERA=1, cam sets ARGON_NO_INFER=1, full sets nothing; \
ARGON_PROFILE=1 is always set. --attach measures an already-running process \
without launching or killing it (indicative, different workload).";

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = |f: fn(&[String]) -> Result<(), String>| {
        f(&args[1..])
            .map(|_| std::process::ExitCode::SUCCESS)
            .unwrap_or_else(|e| {
                eprintln!("xtask: {e}");
                std::process::ExitCode::FAILURE
            })
    };
    match args.first().map(String::as_str) {
        Some("measure") => run(measure),
        Some("compare") => run(compare),
        _ => {
            println!("{USAGE}");
            std::process::ExitCode::from(2)
        }
    }
}

struct MeasureArgs {
    scenario: String,
    seconds: u64,
    warmup: u64,
    env: Vec<(String, String)>,
    exe: Option<String>,
    attach: Option<String>,
    json: Option<String>,
}

fn parse_measure_args(args: &[String]) -> Result<MeasureArgs, String> {
    let mut out = MeasureArgs {
        scenario: "full".into(),
        seconds: 60,
        warmup: 12,
        env: Vec::new(),
        exe: None,
        attach: None,
        json: None,
    };
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let next = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("missing value after {flag}"))
        };
        match flag {
            "--scenario" => out.scenario = next(&mut i)?,
            "--seconds" => {
                out.seconds = next(&mut i)?
                    .parse()
                    .map_err(|_| "--seconds needs a number")?
            }
            "--warmup" => {
                out.warmup = next(&mut i)?
                    .parse()
                    .map_err(|_| "--warmup needs a number")?
            }
            "--env" => {
                let kv = next(&mut i)?;
                let (k, v) = kv
                    .split_once('=')
                    .ok_or_else(|| format!("--env wants KEY=VALUE, got {kv}"))?;
                out.env.push((k.to_string(), v.to_string()));
            }
            "--exe" => out.exe = Some(next(&mut i)?),
            "--attach" => out.attach = Some(next(&mut i)?),
            "--json" => out.json = Some(next(&mut i)?),
            other => return Err(format!("unknown flag {other}\n{USAGE}")),
        }
        i += 1;
    }
    if out.attach.is_some() {
        if out.exe.is_some() || !out.env.is_empty() || out.scenario != "full" || out.warmup != 12 {
            return Err(format!(
                "--attach ignores --exe/--env/--scenario/--warmup (nothing is launched); drop them\n{USAGE}"
            ));
        }
    } else if !matches!(out.scenario.as_str(), "idle" | "cam" | "full") {
        return Err(format!(
            "--scenario must be idle|cam|full, got {}",
            out.scenario
        ));
    }
    Ok(out)
}

/// Kills the child and restores the environment on *every* exit path, including
/// panics (unwind runs Drop). Ctrl+C needs no extra wiring: on Unix SIGINT goes
/// to the whole foreground process group, on Windows the console ctrl event
/// reaches every process sharing the console - both include this child.
/// In --attach mode the lists are empty, so Drop is a no-op by construction.
struct RunGuard {
    child: Option<Child>,
    touched_env: Vec<String>,
    saved_env: Vec<(String, String)>,
}

impl RunGuard {
    fn stop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
            self.child = None;
        }
    }
}

fn env_key_eq(a: &str, b: &str) -> bool {
    #[cfg(windows)]
    {
        a.eq_ignore_ascii_case(b)
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        self.stop();
        // Put the environment back exactly the way we found it, matching the
        // OS's case rules for environment variable names.
        for key in &self.touched_env {
            std::env::remove_var(key);
        }
        for (key, value) in &self.saved_env {
            if self
                .touched_env
                .iter()
                .any(|touched| env_key_eq(touched, key))
            {
                std::env::set_var(key, value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::env_key_eq;

    #[test]
    fn env_keys_match_using_os_rules() {
        #[cfg(windows)]
        assert!(env_key_eq("ARGON_PROFILE", "argon_profile"));
        #[cfg(not(windows))]
        assert!(!env_key_eq("ARGON_PROFILE", "argon_profile"));
    }
}

fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the workspace")
        .to_path_buf()
}

type SharedLines = Arc<Mutex<Vec<String>>>;

fn spawn_reader<R: std::io::Read + Send + 'static>(
    stream: R,
    lines: SharedLines,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stream)
            .lines()
            .map_while(Result::ok)
        {
            lines.lock().unwrap().push(line);
        }
    })
}

fn stat(samples: &[f64]) -> Option<Value> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // Old scripts used the lower middle element; keep that for comparability.
    let median = sorted[(sorted.len() - 1) / 2];
    Some(
        json!({"median": round2(median), "min": round2(sorted[0]), "max": round2(*sorted.last().unwrap())}),
    )
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn mb(bytes: f64) -> f64 {
    bytes / (1024.0 * 1024.0)
}

/// Resolve an --attach argument: numeric = pid, otherwise a process name.
/// Resolved against a fresh full refresh so just-started processes are found.
fn resolve_attach(spec: &str, sys: &System) -> Result<(u32, String), String> {
    if let Ok(pid) = spec.parse::<u32>() {
        return Ok((pid, format!("pid {pid}")));
    }
    let norm = spec.trim_end_matches(".exe").to_ascii_lowercase();
    let mut hits: Vec<(u32, String)> = sys
        .processes()
        .iter()
        .filter_map(|(pid, p)| {
            // sysinfo 0.40 returns OsStr; normalize once for both the compare
            // and the reported name.
            let name = p.name().to_string_lossy().to_string();
            (name.trim_end_matches(".exe").eq_ignore_ascii_case(&norm))
                .then(|| (pid.as_u32(), name))
        })
        .collect();
    hits.sort();
    match hits.len() {
        0 => Err(format!("no process named '{spec}' found")),
        1 => Ok(hits[0].clone()),
        _ => Err(format!(
            "multiple processes match '{spec}' - pass a pid: {}",
            hits.iter()
                .map(|h| h.0.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

fn measure(args: &[String]) -> Result<(), String> {
    let a = parse_measure_args(args)?;

    let mut sys = System::new_all().map_err(|e| format!("sysinfo init failed: {e}"))?;
    let logical_cores = sys.cpus().len().max(1);
    // Note: sysinfo only fills tasks() (thread count) on Linux; Windows/macOS
    // use their own counters in thread_count().
    let refresh_kind = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_tasks();

    // --- target: attach to a running process, or launch under a scenario ---
    let mut guard = RunGuard {
        child: None,
        touched_env: Vec::new(),
        saved_env: Vec::new(),
    };
    let lines: SharedLines = Arc::new(Mutex::new(Vec::new()));
    let mut reader_joins: Vec<std::thread::JoinHandle<()>> = Vec::new();

    let (pid_u32, exe_desc) = if let Some(spec) = &a.attach {
        let (pid, name) = resolve_attach(spec, &sys)?;
        println!(
            "ATTACH: pid={pid} ({name}) - indicative, different workload; not launched or killed by this tool"
        );
        (pid, name)
    } else {
        let exe = a.exe.clone().unwrap_or_else(|| {
            let name = if cfg!(windows) { "Argon.exe" } else { "Argon" };
            workspace_root()
                .join("target/release")
                .join(name)
                .display()
                .to_string()
        });

        // Environment: snapshot, apply scenario + --env (cleared again in Drop).
        let saved_env: Vec<(String, String)> = std::env::vars().collect();
        let mut touched: Vec<String> = vec![
            "ARGON_PROFILE".into(),
            "ARGON_NO_CAMERA".into(),
            "ARGON_NO_INFER".into(),
        ];
        for (k, v) in &a.env {
            if !touched.iter().any(|t| env_key_eq(t, k)) {
                touched.push(k.clone());
            }
            std::env::set_var(k, v);
        }
        std::env::set_var("ARGON_PROFILE", "1");
        match a.scenario.as_str() {
            "idle" => std::env::set_var("ARGON_NO_CAMERA", "1"),
            "cam" => std::env::set_var("ARGON_NO_INFER", "1"),
            _ => {}
        }

        let mut child = Command::new(&exe)
            .current_dir(workspace_root()) // same working directory the old scripts used
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot launch {exe}: {e}"))?;

        let pid_u32 = child.id();
        reader_joins.push(spawn_reader(child.stdout.take().unwrap(), lines.clone()));
        reader_joins.push(spawn_reader(child.stderr.take().unwrap(), lines.clone()));
        guard = RunGuard {
            child: Some(child),
            touched_env: touched,
            saved_env,
        };

        // --- warm-up: let startup, shader compilation, EP selection settle ---
        std::thread::sleep(Duration::from_millis(200));
        let pid = Pid::from_u32(pid_u32);
        // Register the process with sysinfo early so the first sample has a
        // proper previous refresh to diff against.
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, refresh_kind);
        let warmup_end = Instant::now() + Duration::from_secs(a.warmup);
        while Instant::now() < warmup_end {
            std::thread::sleep(Duration::from_millis(200));
            if guard
                .child
                .as_mut()
                .expect("launch mode always has a child here")
                .try_wait()
                .map_err(|e| e.to_string())?
                .is_some()
            {
                guard.stop();
                for j in reader_joins.drain(..) {
                    let _ = j.join();
                }
                return Err(format!(
                    "process exited early (pid {pid_u32}) - last output lines:\n{}",
                    tail(&lines, 8)
                ));
            }
        }
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, refresh_kind);
        (pid_u32, exe)
    };
    let pid = Pid::from_u32(pid_u32);

    println!(
        "scenario={} pid={} target={} cores={} warmup={}s sampling={}s",
        if a.attach.is_some() {
            "attach"
        } else {
            a.scenario.as_str()
        },
        pid_u32,
        exe_desc,
        logical_cores,
        if a.attach.is_some() { 0 } else { a.warmup },
        a.seconds
    );

    // --- sampling: aim for one tick per second; sysinfo normalizes CPU usage by
    // the real elapsed time between refreshes, so slow GPU probes don't skew it ---
    let deadline = Instant::now() + Duration::from_secs(a.seconds);
    let mut next_tick = Instant::now() + Duration::from_secs(1);
    let mut cpu_one: Vec<f64> = Vec::new();
    let mut cpu_total: Vec<f64> = Vec::new();
    let mut mem: Vec<f64> = Vec::new();
    let mut threads: Vec<f64> = Vec::new();
    let mut gpu: Vec<f64> = Vec::new();
    let mut vram: Vec<f64> = Vec::new();
    let mut gpu_state = GpuState::default();
    let mut extra: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut exited_early = false;

    while Instant::now() < deadline {
        let now = Instant::now();
        if next_tick > now {
            std::thread::sleep(next_tick - now);
        } else {
            next_tick = now; // a probe overshot the tick; don't burst-sample
        }
        next_tick += Duration::from_secs(1);

        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), false, refresh_kind);
        // Launch mode: the child handle is the authority on exit (a sysinfo
        // snapshot miss is not - a heavy probe tick can miss a live process).
        if let Some(child) = guard.child.as_mut() {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                println!("child exit status: {status}");
                exited_early = true;
                break;
            }
        }
        // A transient miss under probe load: rescan everything (still without
        // pruning) before believing anything.
        if sys.process(pid).is_none() {
            sys.refresh_processes_specifics(ProcessesToUpdate::All, false, refresh_kind);
        }
        let Some(process) = sys.process(pid) else {
            if guard.child.is_none() {
                // Attach mode: even the full rescan can't see it → really gone.
                exited_early = true;
                break;
            }
            continue; // launch mode: child is alive per try_wait; skip the tick
        };

        // cpu_usage() is % of one core, diffed against the previous refresh.
        let one = process.cpu_usage() as f64;
        cpu_one.push(one);
        cpu_total.push(one / logical_cores as f64);
        threads.push(thread_count(pid_u32, process) as f64);

        let (mem_val, mem_extra) = sample_memory(pid_u32, process.memory() as f64);
        mem.push(mem_val);
        for (k, v) in mem_extra {
            extra.entry(k).or_default().push(v);
        }

        let sample = sample_gpu(pid_u32, &mut gpu_state);
        if let Some(u) = sample.util {
            gpu.push(u);
        }
        if let Some(v) = sample.vram {
            vram.push(v);
        }
        for (name, value) in sample.breakdown {
            let slot = gpu_state.engine_max.entry(name).or_insert(value);
            *slot = slot.max(value);
        }
        for (k, v) in sample.extra {
            extra.entry(k).or_default().push(v);
        }

        println!(
            "  cpu {one:6.1}% (total {:5.1}%)  mem {:7.0} MB  thr {:4.0}  gpu {}  vram {:>9}",
            one / logical_cores as f64,
            mem_val,
            threads.last().unwrap_or(&0.0),
            fmt_pct(sample.util),
            sample
                .vram
                .map(|v| format!("{v:6.1} MB"))
                .unwrap_or_else(|| "n/a".into()),
        );
    }

    guard.stop();
    for j in reader_joins {
        let _ = j.join();
    }

    // --- summary ---
    let all_lines = lines.lock().unwrap().clone();
    let profile_line = all_lines
        .iter()
        .rev()
        .find(|l| l.starts_with("profile: "))
        .map(|l| l[9..].to_string());
    let vram_line = all_lines
        .iter()
        .rev()
        .find(|l| l.starts_with("profile-vram: "))
        .cloned();
    // Startup facts (EP choice, camera mode, render GPU) for the JSON/report.
    let app_lines: Vec<String> = all_lines
        .iter()
        .filter(|l| {
            l.starts_with("face landmarker: ")
                || l.starts_with("camera: ")
                || l.starts_with("gpu #")
                || l.starts_with("config: ")
        })
        .take(6)
        .cloned()
        .collect();

    let metrics = json!({
        "cpu_one_core_pct": stat(&cpu_one),
        "cpu_total_pct": stat(&cpu_total),
        "memory_mb": stat(&mem),
        "threads": stat(&threads),
        "gpu_pct": stat(&gpu),
        "vram_mb": stat(&vram),
    });
    let median_of = |name: &str| {
        metrics
            .get(name)
            .and_then(|v| v.get("median"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    };

    let mem_kind = memory_metric_label();
    let engines = engine_breakdown_line(&gpu_state.engine_max);
    let na = gpu_na_reason(&gpu_state, !gpu.is_empty() || !vram.is_empty());

    println!();
    println!(
        "=== {} | {} | pid {}{}: cpu {:.2}% of one core ({:.2}% of {logical_cores} total) | mem {:.0} MB ({mem_kind}) | threads {} | gpu {} | vram {}{}",
        if a.attach.is_some() { "attach".into() } else { a.scenario.clone() },
        workspace_root().file_name().unwrap_or_default().to_string_lossy(),
        pid_u32,
        if exited_early { ", exited early" } else { "" },
        median_of("cpu_one_core_pct"),
        median_of("cpu_total_pct"),
        median_of("memory_mb"),
        metrics.get("threads").map(|v| v.to_string()).unwrap_or_else(|| "n/a".into()),
        if gpu.is_empty() {
            format!("n/a ({na})")
        } else {
            format!("{:.2}% max-engine{engines}", median_of("gpu_pct"))
        },
        if vram.is_empty() {
            format!("n/a ({na})")
        } else {
            format!("{:.0} MB dedicated", median_of("vram_mb"))
        },
        if exited_early { " | PROCESS EXITED EARLY" } else { "" },
    );
    if a.attach.is_some() {
        println!("     note: attach mode - indicative, different workload (not a controlled scenario run)");
    }
    if !gpu.is_empty() {
        println!(
            "     gpu note: {}{} (medians: {:.2}%; min/max in the JSON)",
            gpu_metric_label(),
            if gpu_state.syswide {
                " [system-wide]"
            } else {
                ""
            },
            median_of("gpu_pct")
        );
    }
    println!("     memory note: numbers are only comparable within the same OS");
    for l in &app_lines {
        println!("     app: {l}");
    }
    if let Some(l) = &profile_line {
        println!("     profile: {l}");
    }
    if let Some(l) = &vram_line {
        println!("     {l}");
    }

    // --- JSON file ---
    if let Some(path) = &a.json {
        let mut extra_json = BTreeMap::new();
        for (k, v) in &extra {
            if let Some(s) = stat(v) {
                extra_json.insert(k.clone(), s);
            }
        }
        let doc = json!({
            "tool": "argon-measure",
            "version": 1,
            "timestamp_unix": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            "os": std::env::consts::OS,
            "scenario": if a.attach.is_some() { "attach".into() } else { a.scenario.clone() },
            "attach": a.attach.is_some(),
            "attach_note": if a.attach.is_some() { Some("indicative, different workload".to_string()) } else { None },
            "exe": exe_desc,
            "pid": pid_u32,
            "seconds": a.seconds,
            "warmup_seconds": if a.attach.is_some() { 0 } else { a.warmup },
            "exited_early": exited_early,
            "os_memory_metric": mem_kind,
            "gpu_metric": gpu_metric_label(),
            "gpu_system_wide": gpu_state.syswide,
            "gpu_na_reason": na,
            "gpu_engines": if gpu_state.engine_max.is_empty() { Value::Null } else { json!(gpu_state.engine_max) },
            "metrics": metrics,
            "extra": extra_json,
            "app_lines": app_lines,
            "profile_line": profile_line,
            "profile_vram_line": vram_line,
        });
        let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("cannot write {path}: {e}"))?;
        println!("json: {path}");
    }

    if exited_early {
        println!(
            "app exited early - last output lines:\n{}",
            tail(&lines, 12)
        );
        return Err("process exited before the end of the run".into());
    }
    Ok(())
}

fn tail(lines: &Mutex<Vec<String>>, n: usize) -> String {
    let v = lines.lock().unwrap();
    v.iter()
        .rev()
        .take(n)
        .rev()
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

fn fmt_pct(v: Option<f64>) -> String {
    match v {
        Some(v) => format!("{v:5.1}%"),
        None => "  n/a".to_string(),
    }
}

fn engine_breakdown_line(engine_max: &BTreeMap<String, f64>) -> String {
    if engine_max.is_empty() {
        return String::new();
    }
    // Only engines that actually did work; the JSON keeps the full breakdown.
    let parts: Vec<String> = engine_max
        .iter()
        .filter(|(_, v)| **v > 0.0)
        .map(|(k, v)| format!("{k} {v:.1}%"))
        .collect();
    if parts.is_empty() {
        " [all engines 0.0%]".into()
    } else {
        format!(" [engines: {}]", parts.join(", "))
    }
}

fn gpu_na_reason(state: &GpuState, got_data: bool) -> String {
    if got_data {
        "n/a".into()
    } else {
        state
            .unavailable
            .clone()
            .unwrap_or_else(|| "no GPU data collected".into())
    }
}

// ---------------------------------------------------------------------------
// Memory. The primary metric differs per OS and is always labelled.
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn memory_metric_label() -> &'static str {
    "Windows private commit bytes; working set reported separately"
}

#[cfg(target_os = "linux")]
fn memory_metric_label() -> &'static str {
    "Linux PSS from smaps_rollup; RSS reported separately"
}

#[cfg(target_os = "macos")]
fn memory_metric_label() -> &'static str {
    "macOS physical footprint (RSS fallback if footprint fails)"
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn memory_metric_label() -> &'static str {
    "RSS (sysinfo)"
}

/// Returns (primary MB, extra named series in MB). `sysinfo_bytes` is the RSS.
fn sample_memory(pid: u32, sysinfo_bytes: f64) -> (f64, Vec<(String, f64)>) {
    let rss_mb = mb(sysinfo_bytes);
    #[cfg(windows)]
    {
        // Private commit needs PagefileUsage from GetProcessMemoryInfo (Task
        // Manager's "Commit size"); sysinfo's memory() is the working set.
        match private_and_ws(pid) {
            Some((priv_bytes, ws_bytes)) => (
                mb(priv_bytes as f64),
                vec![("working_set_mb".into(), mb(ws_bytes as f64))],
            ),
            None => (rss_mb, vec![("rss_fallback_mb".into(), rss_mb)]),
        }
    }
    #[cfg(target_os = "linux")]
    {
        match pss_kb(pid) {
            Some(kb) => (mb(kb as f64 * 1024.0), vec![("rss_mb".into(), rss_mb)]),
            None => (rss_mb, vec![]), // plain RSS fallback
        }
    }
    #[cfg(target_os = "macos")]
    {
        match footprint_bytes(pid) {
            Some(bytes) => (mb(bytes as f64), vec![]),
            None => (rss_mb, vec![("rss_fallback_mb".into(), rss_mb)]),
        }
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        (rss_mb, vec![])
    }
}

/// Thread count per OS. sysinfo fills tasks() on Linux only; Windows uses the
/// ToolHelp thread snapshot, macOS a `ps -M` fallback.
fn thread_count(pid: u32, process: &sysinfo::Process) -> u64 {
    #[cfg(target_os = "linux")]
    {
        let _ = pid;
        process.tasks().map(|t| t.len() as u64).unwrap_or(0)
    }
    #[cfg(windows)]
    {
        let _ = process;
        toolhelp_threads(pid)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = process;
        Command::new("ps")
            .args(["-M", &pid.to_string()])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                let text = String::from_utf8_lossy(&o.stdout);
                text.lines().count().saturating_sub(1) as u64 // minus header
            })
            .unwrap_or(0)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        process.tasks().map(|t| t.len() as u64).unwrap_or(0)
    }
}

/// Thread count via the ToolHelp32 snapshot, the same data Task Manager's
/// "Threads" column shows.
#[cfg(windows)]
fn toolhelp_threads(pid: u32) -> u64 {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if handle == INVALID_HANDLE_VALUE {
            return 0;
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut count = 0u64;
        if Thread32First(handle, &mut entry) != 0 {
            loop {
                if entry.th32OwnerProcessID == pid {
                    count += 1;
                }
                if Thread32Next(handle, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(handle);
        count
    }
}

#[cfg(windows)]
fn private_and_ws(pid: u32) -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = GetProcessMemoryInfo(handle, &mut pmc, pmc.cb);
        CloseHandle(handle);
        (ok != 0).then_some((pmc.PagefileUsage as u64, pmc.WorkingSetSize as u64))
    }
}

#[cfg(target_os = "linux")]
fn pss_kb(pid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
    text.lines().find_map(|l| {
        let rest = l.strip_prefix("Pss:")?;
        rest.split_whitespace().next()?.parse().ok()
    })
}

/// macOS physical footprint via /usr/bin/footprint; works for your own child
/// process without root. Returns None when the tool is missing or refuses
/// → the caller falls back to RSS and the label says so.
#[cfg(target_os = "macos")]
fn footprint_bytes(pid: u32) -> Option<u64> {
    let out = Command::new("/usr/bin/footprint")
        .arg(pid.to_string())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // Lines look like "Physical footprint: 45.6M" (or 12.3K / raw bytes).
    let mut last: Option<u64> = None;
    for line in text.lines() {
        if line.contains("Physical footprint") {
            if let Some(token) = line.split_whitespace().last() {
                last = parse_size_token(token);
            }
        }
    }
    last
}

#[cfg(target_os = "macos")]
fn parse_size_token(token: &str) -> Option<u64> {
    let (num, mult) = match token.as_bytes().last()? {
        b'M' | b'm' => (&token[..token.len() - 1], 1024.0 * 1024.0),
        b'G' | b'g' => (&token[..token.len() - 1], 1024.0 * 1024.0 * 1024.0),
        b'K' | b'k' => (&token[..token.len() - 1], 1024.0),
        _ => (token, 1.0),
    };
    let v: f64 = num.trim().parse().ok()?;
    Some((v * mult) as u64)
}

// ---------------------------------------------------------------------------
// GPU probes. Each is optional and each prints n/a (reason) when unavailable.
// ---------------------------------------------------------------------------

#[derive(Default)]
struct GpuState {
    /// Max per engine/probe name over the run (3D, VideoDecode, sm, enc, ...).
    engine_max: BTreeMap<String, f64>,
    /// Set after a hard failure so the summary can say why there is no data.
    unavailable: Option<String>,
    syswide: bool,
    #[cfg(target_os = "linux")]
    last_drm_ns: Option<BTreeMap<String, u64>>,
    #[cfg(target_os = "linux")]
    last_drm_instant: Option<Instant>,
    #[cfg(target_os = "macos")]
    powermetrics_ok: Option<bool>,
}

struct GpuSample {
    util: Option<f64>,
    vram: Option<f64>,
    breakdown: Vec<(String, f64)>,
    extra: Vec<(String, f64)>,
}

impl GpuSample {
    fn empty() -> Self {
        Self {
            util: None,
            vram: None,
            breakdown: Vec::new(),
            extra: Vec::new(),
        }
    }
}

#[cfg(windows)]
fn gpu_metric_label() -> &'static str {
    "max utilization across the process's GPU engines (Task Manager style), \
     from the same performance counters the old scripts used"
}

#[cfg(target_os = "linux")]
fn gpu_metric_label() -> &'static str {
    "NVIDIA: max(sm, enc, dec) from nvidia-smi pmon; AMD/Intel: DRM engine time from fdinfo"
}

#[cfg(target_os = "macos")]
fn gpu_metric_label() -> &'static str {
    "system-wide GPU active residency via powermetrics (needs sudo)"
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn gpu_metric_label() -> &'static str {
    "none on this OS"
}

fn sample_gpu(_pid: u32, state: &mut GpuState) -> GpuSample {
    #[cfg(windows)]
    {
        gpu_windows(_pid, state)
    }
    #[cfg(target_os = "linux")]
    {
        gpu_linux(_pid, state)
    }
    #[cfg(target_os = "macos")]
    {
        gpu_macos(state)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (_pid, state);
        GpuSample::empty()
    }
}

fn mark_na(state: &mut GpuState, reason: &str) {
    if state.unavailable.is_none() {
        state.unavailable = Some(reason.into());
    }
}

/// Old measure.ps1 GPU logic, with its known problems fixed: utilization is the
/// MAX across the process's engines (the old script summed them) and dedicated
/// VRAM comes from the same GPU Process Memory counter perfprobe.ps1 used.
/// shortcut: the English counter paths only work on English-locale Windows -
/// same limit the old scripts had. Upgrade: localized counter translation.
#[cfg(windows)]
fn gpu_windows(pid: u32, state: &mut GpuState) -> GpuSample {
    // One Get-Counter call per sample; invariant culture so the parse is stable
    // even on German/French Windows. Engine instances contain "engtype_",
    // GPU Process Memory instances do not.
    let script = r#"Get-Counter '\GPU Engine(*)\Utilization Percentage','\GPU Process Memory(*)\Dedicated Usage' -ErrorAction Stop | ForEach-Object { $_.CounterSamples } | ForEach-Object { '{0}|{1}' -f $_.InstanceName, $_.CookedValue.ToString([System.Globalization.CultureInfo]::InvariantCulture) }"#;
    let out = match Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .output()
    {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            mark_na(
                state,
                &format!(
                    "GPU counters unavailable (Get-Counter failed: {})",
                    String::from_utf8_lossy(&o.stderr)
                        .lines()
                        .next()
                        .unwrap_or_default()
                ),
            );
            return GpuSample::empty();
        }
        Err(e) => {
            mark_na(
                state,
                &format!("GPU counters unavailable (powershell: {e})"),
            );
            return GpuSample::empty();
        }
    };
    let prefix = format!("pid_{pid}_");
    let text = String::from_utf8_lossy(&out.stdout);
    let mut util: Option<f64> = None;
    let mut vram_max: Option<f64> = None;
    let mut vram_sum = 0.0;
    let mut breakdown: Vec<(String, f64)> = Vec::new();
    let mut extra: Vec<(String, f64)> = Vec::new();
    for line in text.lines() {
        let Some((instance, value)) = line.split_once('|') else {
            continue;
        };
        let Ok(value) = value.trim().parse::<f64>() else {
            continue;
        };
        if !instance.starts_with(&prefix) {
            continue;
        }
        if let Some(eng) = engine_type(instance) {
            util = Some(util.map_or(value, |m| m.max(value)));
            breakdown.push((format!("util_{eng}"), value));
        } else {
            // Dedicated Usage is in bytes.
            let mb_value = value / (1024.0 * 1024.0);
            vram_max = Some(vram_max.map_or(mb_value, |m| m.max(mb_value)));
            vram_sum += mb_value;
        }
    }
    if vram_max.is_some() {
        // VRAM sum belongs to the JSON extra series, not the engine breakdown.
        extra.push(("gpu_vram_sum_all_phys_mb".into(), vram_sum));
    }
    // Missing instances (app not using the GPU yet) are transient, not an error.
    GpuSample {
        util,
        vram: vram_max,
        breakdown,
        extra,
    }
}

/// Extract 3D / VideoDecode / ... from a GPU Engine instance name.
#[cfg(windows)]
fn engine_type(instance: &str) -> Option<&str> {
    let idx = instance.find("engtype_")?;
    let rest = &instance[idx + "engtype_".len()..];
    Some(rest.split('_').next().unwrap_or(rest))
}

#[cfg(target_os = "linux")]
fn gpu_linux(pid: u32, state: &mut GpuState) -> GpuSample {
    // Preference order: NVIDIA pmon → per-process DRM fdinfo → system-wide sysfs.
    if nvidia_smi_present() {
        if let Some(sample) = nvidia_pmon(pid, state) {
            if sample.util.is_some() || sample.vram.is_some() {
                return sample;
            }
        }
    }
    let fallback = gpu_drm_or_sysfs(pid, state);
    if fallback.util.is_some() || fallback.vram.is_some() {
        return fallback;
    }
    mark_na(
        state,
        "no nvidia-smi; kernel provides no drm fdinfo stats for this pid; no sysfs gpu_busy_percent",
    );
    GpuSample::empty()
}

#[cfg(target_os = "linux")]
fn nvidia_smi_present() -> bool {
    std::env::var("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join("nvidia-smi"))
                .any(|p| p.is_file())
        })
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn drm_fdinfo(pid: u32) -> Option<(BTreeMap<String, u64>, BTreeMap<String, f64>)> {
    let dir = std::fs::read_dir(format!("/proc/{pid}/fdinfo")).ok()?;
    let mut engines: BTreeMap<String, u64> = BTreeMap::new();
    let mut mems: BTreeMap<String, f64> = BTreeMap::new();
    for fd in dir.flatten() {
        let Ok(text) = std::fs::read_to_string(fd.path()) else {
            continue;
        };
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("drm-engine-") {
                if let Some((name, val)) = rest.split_once(':') {
                    if let Some(ns) = val
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<u64>().ok())
                    {
                        engines
                            .entry(name.trim().into())
                            .and_modify(|e| *e = (*e).max(ns))
                            .or_insert(ns);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("drm-memory-") {
                if let Some((name, val)) = rest.split_once(':') {
                    if let Some(kib) = val
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<f64>().ok())
                    {
                        mems.entry(name.trim().into())
                            .and_modify(|e| *e = e.max(kib))
                            .or_insert(kib);
                    }
                }
            }
        }
    }
    if engines.is_empty() {
        None
    } else {
        Some((engines, mems))
    }
}

/// Per-process DRM stats from /proc/<pid>/fdinfo (kernel ≥ 6.x, amdgpu/i915);
/// falls back to system-wide sysfs values, labelled as system-wide.
#[cfg(target_os = "linux")]
fn gpu_drm_or_sysfs(pid: u32, state: &mut GpuState) -> GpuSample {
    if let Some((engines_ns, mem_kib)) = drm_fdinfo(pid) {
        state.syswide = false;
        let Some(prev) = state.last_drm_ns.as_mut() else {
            // First sample only establishes the baseline.
            state.last_drm_ns = Some(engines_ns);
            state.last_drm_instant = Some(Instant::now());
            return GpuSample::empty();
        };
        let dt = state
            .last_drm_instant
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(1.0)
            .max(0.001);
        let mut util = 0.0f64;
        let mut breakdown = Vec::new();
        for (engine, ns) in &engines_ns {
            let delta = ns.saturating_sub(*prev.get(engine).unwrap_or(ns));
            let pct = (delta as f64 / (dt * 1e9) * 100.0).min(100.0);
            breakdown.push((format!("util_drm_{engine}"), pct));
            util = util.max(pct);
        }
        *prev = engines_ns;
        state.last_drm_instant = Some(Instant::now());
        let vram = mem_kib
            .get("vram")
            .map(|kb| kb * 1024.0 / (1024.0 * 1024.0));
        return GpuSample {
            util: Some(util),
            vram,
            breakdown,
            extra: Vec::new(),
        };
    }
    match sysfs_gpu() {
        Some((busy, vram_mb)) => {
            state.syswide = true;
            GpuSample {
                util: Some(busy),
                vram: vram_mb,
                breakdown: Vec::new(),
                extra: Vec::new(),
            }
        }
        None => GpuSample::empty(),
    }
}

#[cfg(target_os = "linux")]
fn drm_fdinfo(pid: u32) -> Option<(BTreeMap<String, u64>, BTreeMap<String, f64>)> {
    let dir = std::fs::read_dir(format!("/proc/{pid}/fdinfo")).ok()?;
    let mut engines: BTreeMap<String, u64> = BTreeMap::new();
    let mut mems: BTreeMap<String, f64> = BTreeMap::new();
    for fd in dir.flatten() {
        let Ok(text) = std::fs::read_to_string(fd.path()) else {
            continue;
        };
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("drm-engine-") {
                if let Some((name, val)) = rest.split_once(':') {
                    if let Some(ns) = val
                        .trim()
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<u64>().ok())
                    {
                        // Same engine can be tracked by several fds; take the max
                        // (each fd counts independently - summing would double).
                        engines
                            .entry(name.trim().into())
                            .and_modify(|e| *e = (*e).max(ns))
                            .or_insert(ns);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("drm-memory-") {
                if let Some((name, val)) = rest.split_once(':') {
                    if let Some(kib) = val
                        .trim()
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<f64>().ok())
                    {
                        // Kernel documents drm-memory-* in KiB.
                        mems.entry(name.trim().into())
                            .and_modify(|e| *e = e.max(kib))
                            .or_insert(kib);
                    }
                }
            }
        }
    }
    if engines.is_empty() {
        None
    } else {
        Some((engines, mems))
    }
}

/// System-wide amdgpu sysfs counters, used only when fdinfo is absent.
#[cfg(target_os = "linux")]
fn sysfs_gpu() -> Option<(f64, Option<f64>)> {
    for entry in std::fs::read_dir("/sys/class/drm").ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("card") || name.contains('-') {
            continue; // skip render nodes cardN-...
        }
        let dev = entry.path().join("device");
        let busy = std::fs::read_to_string(dev.join("gpu_busy_percent"))
            .ok()
            .and_then(|t| t.trim().parse::<f64>().ok());
        let vram = std::fs::read_to_string(dev.join("mem_info_vram_used"))
            .ok()
            .and_then(|t| t.trim().parse::<f64>().ok())
            .map(mb);
        if let Some(busy) = busy {
            return Some((busy, vram));
        }
    }
    None
}

/// macOS: no per-process GPU counter without root, and memory is unified, so
/// VRAM is n/a; GPU utilization only via powermetrics (sudo), system-wide.
#[cfg(target_os = "macos")]
fn gpu_macos(state: &mut GpuState) -> GpuSample {
    if state.powermetrics_ok.is_none() {
        state.powermetrics_ok = Some(
            Command::new("powermetrics")
                .args(["-n", "1", "-i", "1", "--samplers", "gpu_power"])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false),
        );
        if state.powermetrics_ok != Some(true) {
            mark_na(
                state,
                "powermetrics needs sudo (run the tool with sudo for system-wide GPU numbers)",
            );
        }
    }
    if state.powermetrics_ok != Some(true) {
        return GpuSample::empty();
    }
    let out = match Command::new("powermetrics")
        .args(["-n", "1", "-i", "1", "--samplers", "gpu_power"])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => {
            mark_na(state, "powermetrics stopped working");
            return GpuSample::empty();
        }
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut util = None;
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("GPU HW active residency:") {
            if let Some(v) = rest
                .trim()
                .split('%')
                .next()
                .and_then(|v| v.trim().parse::<f64>().ok())
            {
                util = Some(v);
            }
        }
    }
    state.syswide = true;
    GpuSample {
        util,
        vram: None, // unified memory: no dedicated VRAM concept
        breakdown: Vec::new(),
        extra: Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// compare
// ---------------------------------------------------------------------------

const METRIC_ORDER: [&str; 6] = [
    "cpu_one_core_pct",
    "cpu_total_pct",
    "memory_mb",
    "threads",
    "gpu_pct",
    "vram_mb",
];

fn compare(args: &[String]) -> Result<(), String> {
    if args.len() != 2 {
        return Err(format!("compare wants exactly two JSON files\n{USAGE}"));
    }
    let load = |path: &str| -> Result<Value, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        let doc: Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
        if doc.get("tool").and_then(Value::as_str) != Some("argon-measure") {
            return Err(format!("{path} is not an argon-measure JSON file"));
        }
        Ok(doc)
    };
    let before = load(&args[0])?;
    let after = load(&args[1])?;

    println!(
        "compare: {} ({}) → {} ({})",
        args[0],
        before
            .get("scenario")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        args[1],
        after.get("scenario").and_then(Value::as_str).unwrap_or("?"),
    );
    if before.get("os") != after.get("os") {
        println!(
            "WARNING: runs are from different OSes - memory (and GPU) metrics are NOT comparable."
        );
    }

    println!(
        "{:<18}{:>10}{:>10}{:>10}{:>9}",
        "metric", "before", "after", "delta", "Δ%"
    );
    for name in METRIC_ORDER {
        let get = |doc: &Value| {
            doc.get("metrics")
                .and_then(|m| m.get(name))
                .and_then(|s| s.get("median"))
                .and_then(Value::as_f64)
        };
        match (get(&before), get(&after)) {
            (Some(b), Some(a)) => {
                let delta = a - b;
                let pct = if b.abs() < f64::EPSILON {
                    "n/a".into()
                } else {
                    format!("{:+.1}%", delta / b * 100.0)
                };
                println!("{name:<18}{b:>10.2}{a:>10.2}{delta:>+10.2}{pct:>9}");
            }
            (Some(b), None) => println!("{name:<18}{b:>10.2}{:>10}{:>10}{:>9}", "n/a", "-", "-"),
            (None, Some(a)) => println!("{name:<18}{:>10}{a:>10.2}{:>10}{:>9}", "n/a", "-", "-"),
            (None, None) => println!("{name:<18}{:>10}{:>10}{:>10}{:>9}", "n/a", "n/a", "-", "-"),
        }
    }
    for key in ["profile_line", "profile_vram_line"] {
        let b = before.get(key).and_then(Value::as_str);
        let a = after.get(key).and_then(Value::as_str);
        if b.is_some() || a.is_some() {
            println!("{key}: {} → {}", b.unwrap_or("n/a"), a.unwrap_or("n/a"));
        }
    }
    Ok(())
}
