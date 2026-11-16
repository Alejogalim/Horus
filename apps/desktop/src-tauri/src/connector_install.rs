//! Builds one connector's Python environment under the data folder.
//!
//! A packaged build has no checkout and no venv. Installing creates
//! `data/connectors/<name>/.venv` with the pinned requirements and fetches the
//! Camoufox browser. Network is used only here, on an explicit click: pip and
//! `camoufox fetch` are the only commands that reach out.
//!
//! Every step runs one child process and streams its output as lines. On a
//! failure the venv is left in place so a retry can continue, and the error
//! carries the failing step and the last lines of its output.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use thiserror::Error;

const VENV_TIMEOUT: Duration = Duration::from_secs(300);
const PIP_TIMEOUT: Duration = Duration::from_secs(600);
const FETCH_TIMEOUT: Duration = Duration::from_secs(1200);

/// How many trailing output lines an error carries.
const TAIL_LINES: usize = 20;

/// One install at a time; a second call is refused instead of racing the venv.
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// The steps the panel shows, in the order a fresh install meets them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Python,
    Environment,
    Packages,
    Browser,
}

impl Step {
    pub fn id(self) -> &'static str {
        match self {
            Step::Python => "python",
            Step::Environment => "environment",
            Step::Packages => "packages",
            Step::Browser => "browser",
        }
    }
}

/// What the installer reports while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// A step began; the steps arrive in `Step` order.
    Start(Step),
    /// One line of a step's standard output or standard error.
    Line(Step, String),
}

/// A failed install: which step failed, a plain sentence, and the tail.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct InstallError {
    pub step: Step,
    pub message: String,
    pub tail: Vec<String>,
}

impl InstallError {
    fn new(step: Step, message: impl Into<String>) -> Self {
        Self {
            step,
            message: message.into(),
            tail: Vec::new(),
        }
    }

    /// What the final event carries: the sentence, then the tail, one line each.
    pub fn detail(&self) -> String {
        if self.tail.is_empty() {
            self.message.clone()
        } else {
            format!("{}\n{}", self.message, self.tail.join("\n"))
        }
    }
}

/// Where an install reads and writes.
#[derive(Debug, Clone)]
pub struct InstallPaths {
    /// The connector package with `requirements.txt`.
    pub connector_dir: PathBuf,
    /// The venv to build, under `data_dir/connectors/<name>`.
    pub venv_dir: PathBuf,
}

impl InstallPaths {
    pub fn for_connector(name: &str, connector_dir: &Path, data_dir: &Path) -> Self {
        Self {
            connector_dir: connector_dir.to_path_buf(),
            venv_dir: data_dir.join("connectors").join(name).join(".venv"),
        }
    }

    fn requirements(&self) -> PathBuf {
        self.connector_dir.join("requirements.txt")
    }

    fn venv_python(&self) -> PathBuf {
        venv_python(&self.venv_dir)
    }
}

/// Held for the length of one install. Dropping it lets the next one start.
pub struct InstallGuard;

impl InstallGuard {
    pub fn acquire() -> Result<Self, InstallError> {
        INSTALLING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| InstallGuard)
            .map_err(|_| InstallError::new(Step::Python, "a connector is already installing"))
    }
}

impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

/// Take the install slot and build the environment. Tests use this; the
/// command takes the slot itself so a second click fails before a thread.
#[cfg(test)]
pub fn install(
    paths: &InstallPaths,
    progress: impl Fn(Progress) + Sync,
) -> Result<(), InstallError> {
    let guard = InstallGuard::acquire()?;
    install_with_guard(guard, paths, progress)
}

/// Build the environment with the slot already held, so the caller can refuse
/// a second click before spawning a thread.
pub fn install_with_guard(
    _guard: InstallGuard,
    paths: &InstallPaths,
    progress: impl Fn(Progress) + Sync,
) -> Result<(), InstallError> {
    let requirements = paths.requirements();
    if !requirements.is_file() {
        return Err(InstallError::new(
            Step::Environment,
            format!(
                "the connector files are missing (looked for {}).",
                requirements.display()
            ),
        ));
    }

    let python = find_system_python(&progress)?;

    if let Some(parent) = paths.venv_dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            InstallError::new(
                Step::Environment,
                format!("the connector folder could not be created: {e}"),
            )
        })?;
    }

    progress(Progress::Start(Step::Environment));
    let mut venv = Command::new(&python.program);
    venv.args(&python.prefix)
        .arg("-m")
        .arg("venv")
        .arg(&paths.venv_dir);
    run(
        venv,
        "python -m venv",
        Step::Environment,
        VENV_TIMEOUT,
        &progress,
    )?;

    progress(Progress::Start(Step::Packages));
    let mut pip = Command::new(paths.venv_python());
    pip.arg("-m")
        .arg("pip")
        .arg("install")
        .arg("--disable-pip-version-check")
        .arg("-r")
        .arg(&requirements);
    run(pip, "pip install", Step::Packages, PIP_TIMEOUT, &progress)?;

    progress(Progress::Start(Step::Browser));
    let mut fetch = Command::new(paths.venv_python());
    fetch.arg("-m").arg("camoufox").arg("fetch");
    run(
        fetch,
        "camoufox fetch",
        Step::Browser,
        FETCH_TIMEOUT,
        &progress,
    )
}

/// Delete the venv this app built, and nothing else. A path outside
/// `data_dir/connectors` is refused even though it is a whole folder removal.
pub fn remove_venv(data_dir: &Path, venv_dir: &Path) -> Result<(), InstallError> {
    if !venv_dir.exists() {
        return Ok(());
    }
    let connectors = data_dir.join("connectors");
    let root = std::fs::canonicalize(&connectors).unwrap_or(connectors);
    let target = std::fs::canonicalize(venv_dir).map_err(|e| {
        InstallError::new(
            Step::Environment,
            format!("the environment could not be located: {e}"),
        )
    })?;
    if !target.starts_with(&root) || target == root {
        return Err(InstallError::new(
            Step::Environment,
            "refusing to remove a folder outside the data folder's connectors",
        ));
    }
    std::fs::remove_dir_all(&target).map_err(|e| {
        InstallError::new(
            Step::Environment,
            format!("the environment could not be removed: {e}"),
        )
    })
}

/// The interpreter inside one venv, on this platform.
fn venv_python(venv: &Path) -> PathBuf {
    if cfg!(windows) {
        venv.join("Scripts").join("python.exe")
    } else {
        venv.join("bin").join("python")
    }
}

/// A system interpreter to build the venv with, plus any leading arguments
/// (`py -3` on Windows).
struct SystemPython {
    program: String,
    prefix: Vec<String>,
}

impl SystemPython {
    fn label(&self) -> String {
        if self.prefix.is_empty() {
            self.program.clone()
        } else {
            format!("{} {}", self.program, self.prefix.join(" "))
        }
    }
}

fn candidates() -> Vec<SystemPython> {
    if let Some(path) = std::env::var_os("HORUS_SYSTEM_PYTHON") {
        return vec![SystemPython {
            program: path.to_string_lossy().into_owned(),
            prefix: Vec::new(),
        }];
    }
    let mut list = vec![
        SystemPython {
            program: "python3".into(),
            prefix: Vec::new(),
        },
        SystemPython {
            program: "python".into(),
            prefix: Vec::new(),
        },
    ];
    if cfg!(windows) {
        list.push(SystemPython {
            program: "py".into(),
            prefix: vec!["-3".into()],
        });
    }
    list
}

enum VersionCheck {
    Ok,
    TooOld(String),
    Missing,
}

fn check_version(python: &SystemPython) -> VersionCheck {
    let output = Command::new(&python.program)
        .args(&python.prefix)
        .args([
            "-c",
            "import sys;print(sys.version.split()[0], sys.version_info[:2]>=(3,10))",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    match output {
        Err(_) => VersionCheck::Missing,
        Ok(output) if !output.status.success() => VersionCheck::Missing,
        Ok(output) => {
            let text = String::from_utf8_lossy(&output.stdout);
            if text.split_whitespace().any(|word| word == "True") {
                VersionCheck::Ok
            } else {
                VersionCheck::TooOld(
                    text.split_whitespace()
                        .next()
                        .unwrap_or("an older version")
                        .to_owned(),
                )
            }
        }
    }
}

fn find_system_python(progress: &(impl Fn(Progress) + Sync)) -> Result<SystemPython, InstallError> {
    progress(Progress::Start(Step::Python));
    for candidate in candidates() {
        match check_version(&candidate) {
            VersionCheck::Ok => {
                progress(Progress::Line(
                    Step::Python,
                    format!("Found {}", candidate.label()),
                ));
                return Ok(candidate);
            }
            VersionCheck::TooOld(version) => {
                return Err(InstallError::new(
                    Step::Python,
                    format!(
                        "Python {version} is older than 3.10. Install Python 3.10 or newer, then try again."
                    ),
                ));
            }
            VersionCheck::Missing => continue,
        }
    }
    Err(InstallError::new(
        Step::Python,
        "Python 3.10 or newer was not found. Install it from python.org, then try again.",
    ))
}

enum Wait {
    Done(ExitStatus),
    TimedOut,
    Failed,
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Wait {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Wait::Done(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Wait::TimedOut;
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Wait::Failed;
            }
        }
    }
}

/// Run one step, streaming both pipes and keeping the tail for an error.
fn run(
    mut command: Command,
    label: &str,
    step: Step,
    timeout: Duration,
    progress: &(impl Fn(Progress) + Sync),
) -> Result<(), InstallError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| InstallError::new(step, format!("could not start {label}: {e}")))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let tail: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

    let outcome = std::thread::scope(|scope| {
        let mut readers = Vec::new();
        if let Some(stdout) = stdout {
            let tail = &tail;
            readers.push(scope.spawn(move || read_lines(stdout, step, progress, tail)));
        }
        if let Some(stderr) = stderr {
            let tail = &tail;
            readers.push(scope.spawn(move || read_lines(stderr, step, progress, tail)));
        }
        let outcome = wait_with_timeout(&mut child, timeout);
        for reader in readers {
            let _ = reader.join();
        }
        outcome
    });

    match outcome {
        Wait::Done(status) if status.success() => Ok(()),
        Wait::Done(_) => {
            let mut error = InstallError::new(step, format!("{label} failed"));
            error.tail = tail_lines(&tail);
            Err(error)
        }
        Wait::TimedOut => {
            let mut error =
                InstallError::new(step, format!("{label} took too long and was stopped"));
            error.tail = tail_lines(&tail);
            Err(error)
        }
        Wait::Failed => Err(InstallError::new(
            step,
            format!("{label} could not be watched"),
        )),
    }
}

fn tail_lines(tail: &Mutex<VecDeque<String>>) -> Vec<String> {
    tail.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .cloned()
        .collect()
}

fn read_lines<R: Read>(
    reader: R,
    step: Step,
    progress: &(impl Fn(Progress) + Sync),
    tail: &Mutex<VecDeque<String>>,
) {
    let mut reader = BufReader::new(reader);
    let mut buffer = String::new();
    loop {
        buffer.clear();
        match reader.read_line(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = buffer.trim_end_matches(['\r', '\n']).to_owned();
                if line.is_empty() {
                    continue;
                }
                {
                    let mut tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
                    tail.push_back(line.clone());
                    while tail.len() > TAIL_LINES {
                        tail.pop_front();
                    }
                }
                progress(Progress::Line(step, line));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_tests() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(unix)]
    fn write_fake_python(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let path = dir.join("fake-python");
        let script = r#"#!/bin/sh
echo "system $@" >> "$HORUS_TEST_LOG"
if [ "$1" = "-c" ]; then
  echo "3.12.0 True"
  exit 0
fi
if [ "$1" = "-m" ] && [ "$2" = "venv" ]; then
  mkdir -p "$3/bin"
  cat > "$3/bin/python" <<'PY'
#!/bin/sh
echo "venv $@" >> "$HORUS_TEST_LOG"
if [ "$1" = "-m" ] && [ "$2" = "pip" ] && [ -f "$HORUS_TEST_FAILFILE" ]; then
  echo "error: could not install package"
  echo "the last lines of the pip output"
  exit 1
fi
exit 0
PY
  chmod +x "$3/bin/python"
  exit 0
fi
exit 0
"#;
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    fn fixture(root: &Path) -> (InstallPaths, PathBuf, PathBuf) {
        let connector = root.join("checkout").join("vklass");
        std::fs::create_dir_all(&connector).unwrap();
        std::fs::write(connector.join("requirements.txt"), "mcp==2.3.0\n").unwrap();
        let data = root.join("data");
        let paths = InstallPaths::for_connector("vklass", &connector, &data);
        let log = root.join("install.log");
        let fail = root.join("fail");
        (paths, log, fail)
    }

    #[cfg(unix)]
    #[test]
    fn a_successful_install_runs_the_steps_in_order() {
        let _lock = lock_tests();
        let root = tempfile::tempdir().unwrap();
        let (paths, log, fail) = fixture(root.path());
        let fake = write_fake_python(root.path());
        std::env::set_var("HORUS_SYSTEM_PYTHON", &fake);
        std::env::set_var("HORUS_TEST_LOG", &log);
        std::env::set_var("HORUS_TEST_FAILFILE", &fail);

        let progress = Mutex::new(Vec::new());
        let result = install(&paths, |event| {
            progress
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event)
        });

        std::env::remove_var("HORUS_SYSTEM_PYTHON");
        std::env::remove_var("HORUS_TEST_LOG");
        std::env::remove_var("HORUS_TEST_FAILFILE");

        result.expect("the fake interpreter succeeds");
        let started: Vec<Step> = progress
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                Progress::Start(step) => Some(*step),
                Progress::Line(..) => None,
            })
            .collect();
        assert_eq!(
            started,
            vec![
                Step::Python,
                Step::Environment,
                Step::Packages,
                Step::Browser
            ]
        );
        assert!(paths.venv_python().is_file(), "the venv was created");

        let log = std::fs::read_to_string(&log).unwrap();
        let venv_at = log.find("-m venv").expect("venv ran");
        let pip_at = log.find("-m pip install").expect("pip ran");
        let fetch_at = log.find("-m camoufox fetch").expect("fetch ran");
        assert!(venv_at < pip_at && pip_at < fetch_at, "{log}");
        assert!(log.contains("requirements.txt"), "{log}");
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_step_stops_the_run_and_reports_the_tail() {
        let _lock = lock_tests();
        let root = tempfile::tempdir().unwrap();
        let (paths, log, fail) = fixture(root.path());
        let fake = write_fake_python(root.path());
        std::fs::write(&fail, "").unwrap();
        std::env::set_var("HORUS_SYSTEM_PYTHON", &fake);
        std::env::set_var("HORUS_TEST_LOG", &log);
        std::env::set_var("HORUS_TEST_FAILFILE", &fail);

        let progress = Mutex::new(Vec::new());
        let result = install(&paths, |event| {
            progress
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event)
        });

        std::env::remove_var("HORUS_SYSTEM_PYTHON");
        std::env::remove_var("HORUS_TEST_LOG");
        std::env::remove_var("HORUS_TEST_FAILFILE");

        let error = result.expect_err("pip fails");
        assert_eq!(error.step, Step::Packages);
        assert!(
            error
                .tail
                .iter()
                .any(|line| line.contains("could not install")),
            "{:?}",
            error.tail
        );
        assert!(error.detail().contains("pip install failed"), "{error}");

        let started: Vec<Step> = progress
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                Progress::Start(step) => Some(*step),
                Progress::Line(..) => None,
            })
            .collect();
        assert_eq!(
            started,
            vec![Step::Python, Step::Environment, Step::Packages],
            "the browser step must not start after a failure"
        );
        // The half-built venv stays, so the next click can retry.
        assert!(paths.venv_dir.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn a_second_install_is_refused_while_one_runs() {
        let _lock = lock_tests();
        let root = tempfile::tempdir().unwrap();
        let (paths, log, fail) = fixture(root.path());
        let fake = write_fake_python(root.path());
        std::env::set_var("HORUS_SYSTEM_PYTHON", &fake);
        std::env::set_var("HORUS_TEST_LOG", &log);
        std::env::set_var("HORUS_TEST_FAILFILE", &fail);

        let guard = InstallGuard::acquire().unwrap();
        let error = install(&paths, |_| {}).expect_err("the slot is already held");
        assert!(error.message.contains("already installing"), "{error}");

        drop(guard);
        std::env::remove_var("HORUS_SYSTEM_PYTHON");
        std::env::remove_var("HORUS_TEST_LOG");
        std::env::remove_var("HORUS_TEST_FAILFILE");
    }

    #[test]
    fn removal_refuses_a_folder_outside_the_data_dir() {
        let _lock = lock_tests();
        let data = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let venv = outside.path().join(".venv");
        std::fs::create_dir_all(&venv).unwrap();

        let error = remove_venv(data.path(), &venv).expect_err("outside is refused");
        assert!(error.message.contains("outside"), "{error}");
        assert!(venv.is_dir(), "the outside folder is untouched");

        let inside = data.path().join("connectors").join("vklass").join(".venv");
        std::fs::create_dir_all(&inside).unwrap();
        remove_venv(data.path(), &inside).expect("the data-dir venv is removed");
        assert!(!inside.exists());
    }
}
