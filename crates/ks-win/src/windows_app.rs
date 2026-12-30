//! Windows entry point: command-line parsing and `--diagnose`.

use ks_backend::backend::InputBackend;
use ks_config::logsetup;
use ks_text::pyjson::{Indent, JsonOptions, json_dumps};
use ks_updates::SELF_CHECK_ARGUMENT;
use serde_json::json;

use crate::windows_backend::WindowsBackend;
use crate::windows_system::WindowsAutostartManager;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const USAGE: &str = "usage: keyswitch [-h] [--hidden] [--diagnose] [--version]\n";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arguments {
    pub hidden: bool,
    pub diagnose: bool,
    pub no_engine: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Run(Arguments),
    Exit { code: i32, stdout: String, stderr: String },
}

#[must_use]
pub fn parse_arguments(arguments: &[String]) -> Parsed {
    let mut parsed = Arguments::default();
    for argument in arguments {
        match argument.as_str() {
            "-h" | "--help" => {
                return Parsed::Exit {
                    code: 0,
                    stdout: format!("{USAGE}\nKeySwitch UA — перемикання розкладки EN/UA/RU\n"),
                    stderr: String::new(),
                };
            }
            "--version" => {
                return Parsed::Exit { code: 0, stdout: format!("KeySwitch UA {VERSION}\n"), stderr: String::new() };
            }
            // The program that is about to be updated asks whether this copy starts at all. Answered before the log, the settings
            // and the single-instance mutex are touched: that program works, and this copy is gone a moment later.
            SELF_CHECK_ARGUMENT => return Parsed::Exit { code: 0, stdout: String::new(), stderr: String::new() },
            "--hidden" => parsed.hidden = true,
            "--diagnose" => parsed.diagnose = true,
            "--no-engine" => parsed.no_engine = true,
            other => {
                return Parsed::Exit {
                    code: 2,
                    stdout: String::new(),
                    stderr: format!("{USAGE}keyswitch: error: unrecognized arguments: {other}\n"),
                };
            }
        }
    }
    Parsed::Run(parsed)
}

#[must_use]
pub fn diagnose() -> i32 {
    let backend = match WindowsBackend::new(None) {
        Ok(b) => b,
        Err(err) => {
            eprintln!("{err}");
            return 1;
        }
    };
    let probe = backend.probe();
    let autostart = WindowsAutostartManager::new(None, None, None)
        .and_then(|m| m.status())
        .map_or_else(|_| json!(null), |s| json!({ "command": s.command, "effective": s.effective() }));
    let report = json!({
        "keyswitch_ua": VERSION,
        "available": probe.available,
        "session_type": probe.session_type,
        "layouts": probe.xkb_version,
        "layout_codes": backend.layout_codes(),
        "current_group": probe.current_group,
        "autostart": autostart,
        "error": probe.error,
    });
    let options = JsonOptions { ensure_ascii: false, indent: Some(Indent::Spaces(2)), ..JsonOptions::default() };
    println!("{}", json_dumps(&report, &options));
    backend.close();
    i32::from(!probe.available)
}

#[must_use]
pub fn main(arguments: &[String]) -> i32 {
    match parse_arguments(arguments) {
        Parsed::Exit { code, stdout, stderr } => {
            if !stdout.is_empty() {
                print!("{stdout}");
            }
            if !stderr.is_empty() {
                eprint!("{stderr}");
            }
            code
        }
        Parsed::Run(args) => {
            run(args)
        }
    }
}

#[cfg(windows)]
fn run(args: Arguments) -> i32 {
    crate::desktop_app::install_platform();
    logsetup::configure_logging(None);
    if args.diagnose {
        return diagnose();
    }
    crate::desktop_app::run(args)
}

#[cfg(not(windows))]
fn run(args: Arguments) -> i32 {
    logsetup::configure_logging(None);
    if args.diagnose {
        return diagnose();
    }
    eprintln!("This build runs only on Windows");
    1
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags() {
        assert_eq!(parse_arguments(&["--hidden".into()]), Parsed::Run(Arguments { hidden: true, ..Arguments::default() }));
        assert!(matches!(parse_arguments(&["--version".into()]), Parsed::Exit { code: 0, .. }));
        assert!(matches!(parse_arguments(&["--self-check".into()]), Parsed::Exit { code: 0, .. }));
        assert!(matches!(parse_arguments(&["--bad".into()]), Parsed::Exit { code: 2, .. }));
    }
}
