//! Read-only git facts about a project folder: the branch, the last commits
//! and what is uncommitted. Nothing from git is stored in the vault.
//!
//! Only fixed arguments are ever passed to `git`; the only thing that comes
//! from the app is the resolved project root.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

/// How long the git commands together may take.
const GIT_TIMEOUT: Duration = Duration::from_secs(5);
/// How many commits are returned.
const MAX_COMMITS: usize = 10;
/// `log` is asked for this many commits, so a detached or shallow history
/// still fills the list when a line cannot be parsed.
const MAX_COMMITS_ARG: &str = "-10";
/// Field separator inside one formatted log line (a control character that
/// commit subjects practically never contain).
const SEP: char = '\u{1f}';
/// How many uncommitted entries are read before the rest is dropped.
const MAX_CHANGED_FILES: usize = 2_000;
/// The most output any one git command may bring back.
const MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// Top-level arguments passed before every subcommand, so nothing the
/// project's own configuration names can run: no fsmonitor hook, no untracked
/// cache helper, no hooks.
const SAFE_ARGS: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.untrackedCache=false",
    "-c",
    "core.hooksPath=/dev/null",
    "--no-optional-locks",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Commit {
    /// Short hash.
    pub hash: String,
    pub subject: String,
    pub author: String,
    /// Commit time, Unix milliseconds.
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedFile {
    pub path: String,
    /// Git's two-letter code, e.g. " M" or "??".
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitInfo {
    /// Null on a detached HEAD.
    pub branch: Option<String>,
    /// Newest first, at most 10.
    pub commits: Vec<Commit>,
    pub changed: Vec<ChangedFile>,
}

/// Read the repository at `root`, or `None` when it is not a repository (or
/// git is not installed).
pub fn git_info(root: &Path) -> Option<GitInfo> {
    let deadline = Instant::now() + GIT_TIMEOUT;
    // `symbolic-ref` names the branch even in a repository with no commits,
    // where `rev-parse HEAD` fails; on a detached HEAD it fails and gives None.
    let branch = run_git(root, &["symbolic-ref", "--short", "HEAD"], deadline)?;
    let branch = branch.trim();
    let branch = (!branch.is_empty()).then(|| branch.to_owned());

    // A repository with no commits makes `log` fail: that is an empty list,
    // not an error.
    let commits = run_git(
        root,
        &[
            "log",
            MAX_COMMITS_ARG,
            &format!("--format=%h{SEP}%an{SEP}%ct{SEP}%s"),
        ],
        deadline,
    )
    .map(|log| parse_log(&log))
    .unwrap_or_default();

    let changed = run_git(root, &["status", "--porcelain", "-z"], deadline)
        .map(|out| parse_status(&out))
        .unwrap_or_default();

    Some(GitInfo {
        branch,
        commits,
        changed,
    })
}

fn parse_log(log: &str) -> Vec<Commit> {
    log.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, SEP);
            let hash = parts.next()?.trim();
            let author = parts.next()?.trim();
            let at = parts.next()?.trim().parse::<i64>().ok()?;
            let subject = parts.next()?.trim();
            if hash.is_empty() {
                return None;
            }
            Some(Commit {
                hash: hash.to_owned(),
                subject: subject.to_owned(),
                author: author.to_owned(),
                at: at.checked_mul(1000)?,
            })
        })
        .take(MAX_COMMITS)
        .collect()
}

/// Parse `status --porcelain -z`: NUL-separated records of a two-letter code,
/// a space and the path. A rename or copy is followed by its own record with
/// the original path, which is skipped: the list shows where the file is now.
fn parse_status(out: &str) -> Vec<ChangedFile> {
    let mut changed = Vec::new();
    let mut records = out.split('\0');
    while let Some(record) = records.next() {
        if changed.len() >= MAX_CHANGED_FILES {
            break;
        }
        if record.len() < 4 {
            continue;
        }
        let (status, path) = record.split_at(2);
        if status.contains(['R', 'C']) {
            records.next();
        }
        changed.push(ChangedFile {
            path: path[1..].to_owned(),
            status: status.to_owned(),
        });
    }
    changed
}

/// The empty file git should read instead of the machine's or user's config.
fn null_device() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

/// Run one git read with fixed arguments. Returns its standard output as
/// text, or `None` on any failure (missing binary, non-zero exit, timeout).
fn run_git(root: &Path, args: &[&str], deadline: Instant) -> Option<String> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(root)
        // Config overrides first: nothing the project configures may run.
        .args(SAFE_ARGS)
        .args(args)
        // Reading must never take a lock, prompt, or use the machine's or a
        // user's own git configuration.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    // Drain the output on another thread, so a large answer cannot fill the
    // pipe and deadlock while the child is being waited for. The pipe is read
    // to the end, but only the start is kept.
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut chunk = [0u8; 64 * 1024];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = MAX_OUTPUT_BYTES.saturating_sub(kept.len());
                    kept.extend_from_slice(&chunk[..n.min(room)]);
                }
            }
        }
        String::from_utf8_lossy(&kept).into_owned()
    });

    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return reader.join().ok(),
            Ok(Some(_)) => {
                let _ = reader.join();
                return None;
            }
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = reader.join();
                return None;
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = reader.join();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_available() -> bool {
        Command::new("git")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// Run a git command in the test repo with an identity and no user config.
    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "Test Person")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test Person")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("git did not start");
        assert!(status.success(), "git {args:?} failed");
    }

    #[test]
    fn reads_branch_commits_and_changes_from_a_repo() {
        if !git_available() {
            eprintln!("git is not installed: skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-b", "trunk"]);
        std::fs::write(root.join("one.txt"), "one").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "First commit"]);

        let info = git_info(root).expect("a repository should be read");
        assert_eq!(info.branch.as_deref(), Some("trunk"));
        assert_eq!(info.commits.len(), 1);
        assert_eq!(info.commits[0].subject, "First commit");
        assert_eq!(info.commits[0].author, "Test Person");
        assert!(info.commits[0].at > 1_600_000_000_000);
        assert!(info.changed.is_empty());

        std::fs::write(root.join("one.txt"), "changed").unwrap();
        std::fs::write(root.join("new.txt"), "new").unwrap();
        let info = git_info(root).unwrap();
        let changed: Vec<(&str, &str)> = info
            .changed
            .iter()
            .map(|c| (c.status.as_str(), c.path.as_str()))
            .collect();
        assert!(changed.contains(&(" M", "one.txt")), "{changed:?}");
        assert!(changed.contains(&("??", "new.txt")), "{changed:?}");
        // Reading changed nothing in the repository.
        let status = run_git(
            root,
            &["status", "--porcelain", "-z"],
            Instant::now() + GIT_TIMEOUT,
        )
        .unwrap();
        assert_eq!(parse_status(&status), info.changed);
    }

    #[test]
    fn an_empty_repository_shows_its_branch_and_no_commits() {
        if !git_available() {
            eprintln!("git is not installed: skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-b", "trunk"]);

        let info = git_info(root).expect("a repository without commits is still a repository");
        assert_eq!(info.branch.as_deref(), Some("trunk"));
        assert!(info.commits.is_empty());
        assert!(info.changed.is_empty());
    }

    #[test]
    fn the_projects_own_config_cannot_run_a_command() {
        if !git_available() {
            eprintln!("git is not installed: skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-b", "trunk"]);
        std::fs::write(root.join("one.txt"), "one").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "First commit"]);

        // A repository that asks git to run a program on every status.
        let marker = root.join("fsmonitor-ran");
        let script = root.join("fsmonitor.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        git(
            root,
            &["config", "core.fsmonitor", script.to_str().unwrap()],
        );
        // Only meaningful when plain git status would actually run it.
        if git_runs_fsmonitor(root) {
            std::fs::remove_file(&marker).unwrap();
            git_info(root).expect("the repository should be read");
            assert!(
                !marker.exists(),
                "git ran a command named by the project's config"
            );
        }
    }

    /// Whether this git version runs a string `core.fsmonitor` on `status`.
    /// Older versions ignore it, in which case the test above cannot tell.
    fn git_runs_fsmonitor(root: &Path) -> bool {
        let marker = root.join("fsmonitor-ran");
        let ran = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["status", "--porcelain"])
            .env("GIT_CONFIG_GLOBAL", null_device())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        ran && marker.exists()
    }

    #[test]
    fn a_plain_folder_has_no_git_info() {
        if !git_available() {
            eprintln!("git is not installed: skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        // A temporary folder is outside any repository: rev-parse fails.
        assert_eq!(git_info(dir.path()), None);
    }

    #[test]
    fn parses_log_and_status_lines() {
        let log = format!("abc123{SEP}Ada{SEP}1700000000{SEP}Add things\n");
        let commits = parse_log(&log);
        assert_eq!(
            commits,
            [Commit {
                hash: "abc123".into(),
                subject: "Add things".into(),
                author: "Ada".into(),
                at: 1_700_000_000_000,
            }]
        );
        assert!(parse_log("garbage").is_empty());

        // NUL-separated, as `status --porcelain -z` prints it. A rename's
        // second record is the old path and is dropped.
        let status =
            parse_status(" M src/main.rs\0?? new file.txt\0R  new name.txt\0old name.txt\0");
        assert_eq!(
            status,
            [
                ChangedFile {
                    path: "src/main.rs".into(),
                    status: " M".into()
                },
                ChangedFile {
                    path: "new file.txt".into(),
                    status: "??".into()
                },
                ChangedFile {
                    path: "new name.txt".into(),
                    status: "R ".into()
                },
            ]
        );

        // The list stops at its cap instead of following a huge answer.
        let many = "?? f\0".repeat(MAX_CHANGED_FILES + 10);
        assert_eq!(parse_status(&many).len(), MAX_CHANGED_FILES);
    }
}
