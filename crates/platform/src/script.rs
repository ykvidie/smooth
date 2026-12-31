//! Programs and scripts of the user: run one for its answer, or start one and leave it alone.
use std::ffi::OsString;
use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;
use windows::core::{Owned, Result};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::{OpenThread, ResumeThread, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME};

/// More than this is no answer.
const MOST: usize = 64 * 1024;

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// It could not be started.
    Missing,
    /// It took too long and was stopped.
    Slow,
    /// It said too much and was stopped.
    Much,
    /// How it ended, and the first thing it complained about.
    Code(i32, String),
}

fn is_ps1(p: &str) -> bool {
    Path::new(p).extension().is_some_and(|e| e.eq_ignore_ascii_case("ps1"))
}

/// What Windows PowerShell is told to run a script file. It would answer in the old encoding of the console otherwise.
fn ps1(args: &[String]) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    // In quotes, `-Name` would be a value and not the name of one.
    let name = |s: &str| s.strip_prefix('-').is_some_and(|n| n.starts_with(|c: char| c.is_ascii_alphabetic()) && n.bytes().all(|b| b.is_ascii_alphanumeric()));
    let rest: String = args[1..].iter().map(|a| format!(" {}", if name(a) { a.clone() } else { quote(a) })).collect();
    format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; & {}{rest}; if (-not $?) {{ exit 1 }}", quote(&args[0]))
}

fn command(args: &[String]) -> Command {
    let mut c = if is_ps1(&args[0]) {
        let windows = std::env::var_os("SystemRoot").unwrap_or(OsString::from("C:\\Windows"));
        let mut c = Command::new(PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        c.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-Command", &ps1(args)]);
        c
    } else {
        let mut c = Command::new(&args[0]);
        c.args(&args[1..]);
        c
    };
    if let Some(dir) = Path::new(&args[0]).parent().filter(|d| d.is_absolute() && d.is_dir()) {
        c.current_dir(dir);
    }
    c
}

/// Everything a script starts belongs to its job and ends with it, also when Smooth itself is killed.
struct Job(Owned<HANDLE>);
impl Job {
    fn new() -> Result<Job> {
        unsafe {
            let j = Job(Owned::new(CreateJobObjectW(None, None)?));
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(*j.0, JobObjectExtendedLimitInformation, &limits as *const _ as _, size_of_val(&limits) as u32)?;
            Ok(j)
        }
    }
    /// Take in a process that has not begun yet, and let it begin.
    fn begin(&self, c: &Child) -> Result<()> {
        unsafe {
            AssignProcessToJobObject(*self.0, HANDLE(c.as_raw_handle()))?;
            let all = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?);
            let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
            let mut more = Thread32First(*all, &mut t);
            while more.is_ok() {
                if t.th32OwnerProcessID == c.id() {
                    let thread = Owned::new(OpenThread(THREAD_SUSPEND_RESUME, false, t.th32ThreadID)?);
                    ResumeThread(*thread);
                    return Ok(());
                }
                more = Thread32Next(*all, &mut t);
            }
            Err(windows::Win32::Foundation::E_FAIL.into())
        }
    }
    fn end(&self) {
        let _ = unsafe { TerminateJobObject(*self.0, 1) };
    }
}

/// Reads on a thread of its own, so that nobody waits for a pipe. `None`: it was too much; the pipe is closed then.
fn listen(from: impl Read + Send + 'static) -> Receiver<Option<Vec<u8>>> {
    let (tx, rx) = channel();
    crate::util::thread("script-output", move || {
        let mut out = vec![];
        let _ = from.take(MOST as u64 + 1).read_to_end(&mut out);
        let _ = tx.send((out.len() <= MOST).then_some(out));
    });
    rx
}

/// Run it without a window and wait for its answer. What it has started ends with it.
pub fn run(args: &[String], timeout: Duration) -> std::result::Result<String, Fail> {
    if args.is_empty() || is_ps1(&args[0]) && !Path::new(&args[0]).is_file() {
        return Err(Fail::Missing);
    }
    let job = Job::new().map_err(|_| Fail::Missing)?;
    let mut c = command(args);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0);
    let mut c = c.spawn().map_err(|_| Fail::Missing)?;
    if job.begin(&c).is_err() {
        let _ = c.kill();
        return Err(Fail::Missing);
    }
    let (Some(out), Some(err)) = (c.stdout.take().map(listen), c.stderr.take().map(listen)) else { return Err(Fail::Missing) };
    let ended = unsafe { WaitForSingleObject(HANDLE(c.as_raw_handle()), timeout.as_millis() as u32) } == WAIT_OBJECT_0;
    // Also whatever it left behind, which may still hold the pipes.
    job.end();
    let code = c.wait().ok().and_then(|s| s.code()).unwrap_or(1);
    let get = |r: Receiver<_>| r.recv_timeout(Duration::from_secs(2)).unwrap_or(Some(vec![]));
    let (Some(out), err) = (get(out), get(err).unwrap_or_default()) else { return Err(Fail::Much) };
    if !ended {
        return Err(Fail::Slow);
    }
    let [out, err] = [out, err].map(|b| String::from_utf8_lossy(&b).into_owned());
    // PowerShell goes on after a mistyped command and ends as if all were well.
    if code != 0 || out.trim().is_empty() && !err.trim().is_empty() {
        let first = err.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        return Err(Fail::Code(code, first.chars().take(200).collect()));
    }
    Ok(out)
}

/// Start it and leave it alone: it has all the time it wants and outlives Smooth. A script gets no window, a program its own.
pub fn start(args: &[String]) -> bool {
    match args {
        [] => false,
        [one] if !is_ps1(one) => crate::util::open(one),
        _ => {
            let mut c = command(args);
            c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            if is_ps1(&args[0]) {
                c.creation_flags(CREATE_NO_WINDOW.0);
            }
            c.spawn().is_ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A script in a folder of its own, saved the way that Windows PowerShell reads right.
    struct File(PathBuf);
    impl File {
        fn new(name: &str, text: &str) -> File {
            let dir = std::env::temp_dir().join(format!("smooth's tiles {} {name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let f = dir.join(format!("{name}.ps1"));
            std::fs::write(&f, format!("\u{feff}{text}")).unwrap();
            File(f)
        }
        fn run(&self, more: &[&str], secs: u64) -> std::result::Result<String, Fail> {
            let args: Vec<String> = [self.0.to_str().unwrap()].iter().chain(more).map(|s| s.to_string()).collect();
            run(&args, Duration::from_secs(secs))
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }
    fn alive(pid: u32) -> bool {
        crate::util::process_path(pid).is_some()
    }

    #[test]
    fn script_answers_in_any_language_from_any_folder() {
        let f = File::new("say", "param($Who, $What)\n\"Giá vàng: $Who $What\"\n(Get-Location).Path");
        let out = f.run(&["-What", "it's", "-Who", "84,2 ₫"], 20).unwrap();
        let mut lines = out.trim_start_matches('\u{feff}').lines();
        assert_eq!(lines.next(), Some("Giá vàng: 84,2 ₫ it's"));
        assert!(lines.next().unwrap().contains("smooth's tiles"));
    }
    #[test]
    fn script_errors_are_told() {
        assert_eq!(File::new("exit", "'half'; exit 3").run(&[], 20), Err(Fail::Code(1, String::new())));
        let r = File::new("typo", "Get-Nothing-Like-This").run(&[], 20);
        assert!(matches!(&r, Err(Fail::Code(0, e)) if e.contains("Get-Nothing-Like-This")), "{r:?}");
        let r = File::new("throw", "throw 'no network'").run(&[], 20);
        assert!(matches!(&r, Err(Fail::Code(1, e)) if e.contains("no network")), "{r:?}");
        assert_eq!(File::new("none", "").run(&[], 20), Ok(String::new()));
        for missing in ["C:\\nowhere\\x.ps1", "no-such-program-here"] {
            assert_eq!(run(&[missing.into()], Duration::from_secs(5)), Err(Fail::Missing));
        }
        let cmd = |s: &str| run(&["cmd".into(), "/c".into(), s.into()], Duration::from_secs(10));
        assert_eq!(cmd("exit 7"), Err(Fail::Code(7, String::new())));
        assert_eq!(cmd("echo hi").unwrap().trim(), "hi");
    }
    #[test]
    fn script_that_hangs_is_stopped_with_its_children() {
        let f = File::new("hang", "$p = Start-Process ping -ArgumentList '-n 60 127.0.0.1' -NoNewWindow -PassThru\nSet-Content \"$PSScriptRoot\\pid\" $p.Id\nStart-Sleep 60");
        let began = Instant::now();
        assert_eq!(f.run(&[], 6), Err(Fail::Slow));
        assert!(began.elapsed() < Duration::from_secs(10));
        let pid = std::fs::read_to_string(f.0.with_file_name("pid")).unwrap().trim().parse().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!alive(pid));
    }
    #[test]
    fn script_that_leaves_a_child_behind_answers_at_once() {
        let f = File::new("leave", "Start-Process ping -ArgumentList '-n 60 127.0.0.1' -NoNewWindow\n'done'");
        let began = Instant::now();
        assert!(f.run(&[], 30).unwrap().contains("done"));
        assert!(began.elapsed() < Duration::from_secs(20));
    }
    #[test]
    fn script_that_never_stops_talking() {
        assert_eq!(File::new("much", "'x' * 200000").run(&[], 20), Err(Fail::Much));
    }
}
