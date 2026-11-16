//! What a connector needs before it can run, and how to fix what is missing.
//!
//! The probe only reads files and runs two cheap Python commands; it never
//! starts a connector. That keeps the status screen honest while the vault is
//! locked or the Experimental connectors switch is off.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use horus_core::connectors::ConnectorPaths;
use serde::Serialize;
use specta::Type;
use tauri::Manager;

use crate::commands::AppState;

/// A Python probe is cheap, but a broken interpreter must not hang the panel.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Stable ids the panel uses to lay out its checklist.
pub const ITEM_PYTHON: &str = "python";
pub const ITEM_FILES: &str = "files";
pub const ITEM_PACKAGES: &str = "packages";
pub const ITEM_CAMOUFOX: &str = "camoufox";

/// One thing that is missing, in a sentence, with the command that fixes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequirementProblem {
    pub item: &'static str,
    pub message: String,
    pub fix: String,
}

/// The answer of one connector's probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirements {
    pub python_found: bool,
    pub entry_found: bool,
    pub packages_ok: bool,
    pub camoufox_ok: bool,
    pub problems: Vec<RequirementProblem>,
}

impl Requirements {
    pub fn is_ok(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Probe one connector's files and its venv. Spawns Python only when the
/// interpreter exists; with nothing installed this does no work at all.
pub fn check(paths: &ConnectorPaths) -> Requirements {
    let python_found = paths.python.is_file();
    let entry_found = paths.entry.is_file();
    let dir = connector_dir(paths);
    let mut problems = Vec::new();

    if !python_found {
        problems.push(RequirementProblem {
            item: ITEM_PYTHON,
            message: format!(
                "Python was not found at {}. The connector runs in its own venv.",
                paths.python.display()
            ),
            fix: venv_fix(&dir),
        });
    }
    if !entry_found {
        problems.push(RequirementProblem {
            item: ITEM_FILES,
            message: format!(
                "The connector files are missing (looked for {}).",
                paths.entry.display()
            ),
            fix: format!(
                "Reinstall Horus, or point the connector's HORUS_*_CONNECTOR_DIR at a copy of {}.",
                dir.display()
            ),
        });
    }

    let mut packages_ok = false;
    let mut camoufox_ok = false;
    if python_found {
        match probe(&paths.python, &["-c", "import camoufox, mcp"]) {
            Probe::Failed => {
                problems.push(RequirementProblem {
                    item: ITEM_PACKAGES,
                    message:
                        "The Python packages (Camoufox and mcp) are not installed for the connector."
                            .into(),
                    fix: packages_fix(&dir, &paths.python),
                });
            }
            Probe::TimedOut => {
                problems.push(RequirementProblem {
                    item: ITEM_PACKAGES,
                    message: "Python did not answer while checking its packages.".into(),
                    fix: packages_fix(&dir, &paths.python),
                });
            }
            Probe::Ok | Probe::UnknownCommand => {
                packages_ok = true;
                // The pinned Camoufox release has a `path` subcommand. An older
                // one without it still proves the package by importing, which
                // just succeeded, so the fallback passes.
                match probe(&paths.python, &["-m", "camoufox", "path"]) {
                    Probe::Ok | Probe::UnknownCommand => camoufox_ok = true,
                    Probe::Failed | Probe::TimedOut => {
                        problems.push(RequirementProblem {
                            item: ITEM_CAMOUFOX,
                            message:
                                "Camoufox is importable but its command did not answer, so the browser is not ready."
                                    .into(),
                            fix: format!("{} -m camoufox fetch", paths.python.display()),
                        });
                    }
                }
            }
        }
    }

    Requirements {
        python_found,
        entry_found,
        packages_ok,
        camoufox_ok,
        problems,
    }
}

/// The folder the connector lives in: the entry point's parent.
fn connector_dir(paths: &ConnectorPaths) -> PathBuf {
    paths
        .entry
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| paths.entry.clone())
}

/// The connector's own venv, and the interpreter inside it.
fn venv_python(dir: &Path) -> PathBuf {
    let venv = dir.join(".venv");
    if cfg!(windows) {
        venv.join("Scripts").join("python.exe")
    } else {
        venv.join("bin").join("python")
    }
}

fn venv_fix(dir: &Path) -> String {
    format!(
        "python3 -m venv {} && {} -m pip install -r {}",
        dir.join(".venv").display(),
        venv_python(dir).display(),
        dir.join("requirements.txt").display()
    )
}

fn packages_fix(dir: &Path, python: &Path) -> String {
    format!(
        "{} -m pip install -r {}",
        python.display(),
        dir.join("requirements.txt").display()
    )
}

enum Probe {
    Ok,
    /// The package is there but the command is not: an older release.
    UnknownCommand,
    Failed,
    TimedOut,
}

/// Run one Python command with a hard limit. Only an exit code matters here,
/// except that a missing Camoufox subcommand is told apart by its message, so
/// stderr is kept and stdout is dropped.
fn probe(python: &Path, args: &[&str]) -> Probe {
    let mut child = match Command::new(python)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return Probe::Failed,
    };
    let stderr = spawn_reader(child.stderr.take());
    let outcome = wait_with_timeout(&mut child);
    let stderr = stderr.join().unwrap_or_default();
    match outcome {
        Some(status) if status.success() => Probe::Ok,
        Some(_) => {
            let text = String::from_utf8_lossy(&stderr).into_owned();
            // Click says "No such command" for a missing subcommand.
            if text.contains("No such command") || text.contains("No such option") {
                Probe::UnknownCommand
            } else {
                Probe::Failed
            }
        }
        None => Probe::TimedOut,
    }
}

fn spawn_reader<R: Read + Send + 'static>(reader: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(mut reader) = reader {
            let _ = reader.read_to_end(&mut buffer);
        }
        buffer
    })
}

/// Wait for the child, killing it once the budget is spent.
fn wait_with_timeout(child: &mut Child) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct RequirementItemDto {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub problem: Option<String>,
    pub fix: Option<String>,
}

#[derive(Debug, Serialize, Type)]
pub struct ConnectorRequirementsDto {
    pub id: String,
    pub name: String,
    pub ok: bool,
    pub items: Vec<RequirementItemDto>,
}

fn item(id: &str, label: &str, ok: bool, requirements: &Requirements) -> RequirementItemDto {
    let problem = requirements.problems.iter().find(|item| item.item == id);
    RequirementItemDto {
        id: id.to_owned(),
        label: label.to_owned(),
        ok,
        problem: problem.map(|problem| problem.message.clone()),
        fix: problem.map(|problem| problem.fix.clone()),
    }
}

/// The checklist the Connector screen shows: one row per requirement, in the
/// order a fresh install meets them.
pub fn requirements_dto(
    id: &str,
    name: &str,
    requirements: &Requirements,
) -> ConnectorRequirementsDto {
    ConnectorRequirementsDto {
        id: id.to_owned(),
        name: name.to_owned(),
        ok: requirements.is_ok(),
        items: vec![
            item(
                ITEM_PYTHON,
                "Python",
                requirements.python_found,
                requirements,
            ),
            item(
                ITEM_PACKAGES,
                "Packages",
                requirements.packages_ok,
                requirements,
            ),
            item(
                ITEM_CAMOUFOX,
                "Camoufox",
                requirements.camoufox_ok,
                requirements,
            ),
            item(
                ITEM_FILES,
                "Connector files",
                requirements.entry_found,
                requirements,
            ),
        ],
    }
}

/// The requirements for every connector this build knows. Safe while locked or
/// while the switch is off: it starts no connector process.
#[tauri::command]
#[specta::specta]
pub async fn connectors_requirements(app: tauri::AppHandle) -> Vec<ConnectorRequirementsDto> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        [
            ("vklass", "Vklass", &state.connectors.vklass),
            ("google", "Google", &state.connectors.google),
        ]
        .into_iter()
        .map(|(id, name, host)| {
            let requirements = check(host.paths());
            requirements_dto(id, name, &requirements)
        })
        .collect()
    })
    .await
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn missing_paths() -> ConnectorPaths {
        ConnectorPaths {
            python: PathBuf::from("/nonexistent/connectors/vklass/.venv/bin/python"),
            entry: PathBuf::from("/nonexistent/connectors/vklass/run.py"),
        }
    }

    #[test]
    fn a_missing_python_and_entry_produce_problems_without_spawning() {
        let requirements = check(&missing_paths());
        assert!(!requirements.python_found);
        assert!(!requirements.entry_found);
        assert!(!requirements.packages_ok);
        assert!(!requirements.camoufox_ok);
        assert!(!requirements.is_ok());
        assert_eq!(requirements.problems.len(), 2);

        let python = requirements
            .problems
            .iter()
            .find(|problem| problem.item == ITEM_PYTHON)
            .expect("the python problem is named");
        assert!(python.message.contains("Python"), "{}", python.message);
        assert!(
            python.fix.contains("python3 -m venv") && python.fix.contains("pip install -r"),
            "{}",
            python.fix
        );

        let files = requirements
            .problems
            .iter()
            .find(|problem| problem.item == ITEM_FILES)
            .expect("the files problem is named");
        assert!(files.message.contains("missing"), "{}", files.message);
        assert!(files.fix.starts_with("Reinstall Horus"), "{}", files.fix);
    }

    #[test]
    fn the_checklist_lists_the_four_rows_and_hides_fixed_ones() {
        let requirements = check(&missing_paths());
        let dto = requirements_dto("vklass", "Vklass", &requirements);
        assert_eq!(dto.id, "vklass");
        assert_eq!(dto.name, "Vklass");
        assert!(!dto.ok);
        assert_eq!(
            dto.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec![ITEM_PYTHON, ITEM_PACKAGES, ITEM_CAMOUFOX, ITEM_FILES]
        );
        let python = dto
            .items
            .iter()
            .find(|item| item.id == ITEM_PYTHON)
            .unwrap();
        assert!(!python.ok);
        assert!(python.problem.is_some());
        assert!(python.fix.is_some());
        // Packages and Camoufox were not probed without Python, so they have no
        // separate problem sentence to show.
        let packages = dto
            .items
            .iter()
            .find(|item| item.id == ITEM_PACKAGES)
            .unwrap();
        assert!(!packages.ok);
        assert!(packages.problem.is_none());
    }
}
