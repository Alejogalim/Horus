//! `horus-mcp`: the small helper an MCP client launches to read Horus.
//!
//! ```text
//! claude mcp add horus -- /path/to/horus-mcp --token horus_…
//! ```
//!
//! The token can also come from `HORUS_TOKEN`, which keeps it out of the
//! process list. The data dir defaults to the app's own folder and can be
//! pointed elsewhere with `--data-dir` or `HORUS_DATA_DIR` for a throwaway
//! vault.
//!
//! The process itself holds nothing: it forwards `tools/list` and `tools/call`
//! to the running Horus over the local socket, so all permission checks happen
//! in the app. When Horus is locked or not running the answer is one readable
//! sentence, which is what the model passes on.

mod client;
mod mcp;

use std::path::PathBuf;

use client::DoorClient;
use mcp::HorusMcp;

fn main() {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("horus-mcp: {message}");
            std::process::exit(2);
        }
    };
    if options.help {
        print_help();
        return;
    }
    let token = match options.token {
        Some(token) => token,
        None => {
            eprintln!(
                "horus-mcp: no token. Pass --token horus_… or set HORUS_TOKEN.\n\
                 Pair an app in Horus (Connected apps) to get one."
            );
            std::process::exit(2);
        }
    };
    run(options.data_dir, token);
}

/// Serve MCP over stdio until the client closes it.
fn run(data_dir: PathBuf, token: String) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("horus-mcp: could not start: {error}");
            std::process::exit(1);
        }
    };
    runtime.block_on(async move {
        let server = HorusMcp::new(DoorClient::new(&data_dir, token));
        // A transport error at startup means stdio itself is broken, which no
        // retry can fix.
        let running = match rmcp::serve_server(server, rmcp::transport::io::stdio()).await {
            Ok(running) => running,
            Err(error) => {
                eprintln!("horus-mcp: could not start the MCP session: {error}");
                std::process::exit(1);
            }
        };
        // `waiting` returns when the client closes stdin.
        let _ = running.waiting().await;
    });
}

struct Options {
    token: Option<String>,
    data_dir: PathBuf,
    help: bool,
}

impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut token = std::env::var("HORUS_TOKEN").ok().filter(|t| !t.is_empty());
        let mut data_dir = std::env::var_os("HORUS_DATA_DIR").map(PathBuf::from);
        let mut help = false;

        let mut args = args.peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--token" => {
                    token = Some(
                        args.next()
                            .ok_or_else(|| "--token needs a value".to_owned())?,
                    );
                }
                "--data-dir" => {
                    data_dir = Some(PathBuf::from(
                        args.next()
                            .ok_or_else(|| "--data-dir needs a value".to_owned())?,
                    ));
                }
                "--help" | "-h" => help = true,
                other => return Err(format!("unknown option: {other}")),
            }
        }

        Ok(Self {
            token,
            data_dir: data_dir.unwrap_or_else(default_data_dir),
            help,
        })
    }
}

/// The app's data dir, matching what the Tauri app uses.
fn default_data_dir() -> PathBuf {
    if let Some(dir) = dirs_data_dir() {
        return dir.join("app.horus.desktop");
    }
    PathBuf::from(".horus")
}

/// The platform's data folder, without pulling in a crate for one join.
fn dirs_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        if let Some(dir) = std::env::var_os("XDG_DATA_HOME") {
            return Some(PathBuf::from(dir));
        }
        return std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"));
    }
    #[cfg(target_os = "macos")]
    {
        return std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Library/Application Support"));
    }
    #[cfg(target_os = "windows")]
    {
        return std::env::var_os("APPDATA").map(PathBuf::from);
    }
    #[allow(unreachable_code)]
    None
}

fn print_help() {
    println!(
        "horus-mcp: MCP server that reads the user's Horus vault.\n\
         \n\
         Usage: horus-mcp --token <token> [--data-dir <dir>]\n\
         \n\
         Options:\n\
           --token <token>     The token from Horus' Connected apps screen.\n\
                               May also be set as HORUS_TOKEN.\n\
           --data-dir <dir>    Horus' data folder. Defaults to the platform's\n\
                               app data folder; HORUS_DATA_DIR overrides it.\n\
           -h, --help          Show this message.\n\
         \n\
         Horus must be running and unlocked for tool calls to answer."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failure that is not one of the door's codes still reads well.
    #[test]
    fn options_read_the_token_from_the_flag_or_the_environment() {
        let parsed =
            Options::parse(["--token", "horus_abc"].into_iter().map(String::from)).unwrap();
        assert_eq!(parsed.token.as_deref(), Some("horus_abc"));

        let parsed =
            Options::parse(["--data-dir", "/tmp/vault"].into_iter().map(String::from)).unwrap();
        assert_eq!(parsed.data_dir, PathBuf::from("/tmp/vault"));
    }

    #[test]
    fn a_missing_value_is_an_error_not_a_panic() {
        assert!(Options::parse(["--token"].into_iter().map(String::from)).is_err());
        assert!(Options::parse(["--nonsense"].into_iter().map(String::from)).is_err());
    }
}
