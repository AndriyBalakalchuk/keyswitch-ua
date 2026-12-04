//! The macOS application entry point: command-line flags, diagnostics, and update helper.

use ks_backend::InputBackend;
use ks_text::{Indent, JsonOptions, json_dumps};
use serde_json::json;

use crate::constants::{FINISH_UPDATE_ARGUMENT, SOURCE_AX};
use crate::macos_backend::MacBackend;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const USAGE: &str = "usage: keyswitch [--hidden] [--diagnose] [--version] [-h]\n";

#[must_use]
pub fn diagnose() -> i32 {
    let backend = match MacBackend::new(None) {
        Ok(backend) => backend,
        Err(error) => {
            eprintln!("{error}");
            return 1;
        }
    };
    let probe = backend.probe();
    let permission = backend.permission_granted();
    let report = json!({
        "keyswitch_ua": VERSION,
        "available": probe.available,
        "session_type": probe.session_type,
        "display": probe.display,
        "hook": probe.record_version,
        "injection": probe.xtest_version,
        "layouts": probe.xkb_version,
        "layout_codes": backend.layout_codes(),
        "current_group": probe.current_group,
        "accessibility_permission": permission,
        "source": SOURCE_AX,
        "error": probe.error,
    });
    let options = JsonOptions { ensure_ascii: false, indent: Some(Indent::Spaces(2)), ..JsonOptions::default() };
    println!("{}", json_dumps(&report, &options));
    backend.close();
    i32::from(!probe.available)
}

#[must_use]
pub fn main(arguments: &[String]) -> i32 {
    if arguments.first().map(String::as_str) == Some(FINISH_UPDATE_ARGUMENT) {
        return finish_update(arguments.get(1..).unwrap_or_default());
    }
    let (mut hidden, mut wants_diagnose, mut no_engine) = (false, false, false);
    for argument in arguments {
        match argument.as_str() {
            "--hidden" => hidden = true,
            "--diagnose" => wants_diagnose = true,
            "--no-engine" => no_engine = true,
            "--version" => {
                println!("KeySwitch UA {VERSION}");
                return 0;
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return 0;
            }
            other => {
                eprintln!("{USAGE}keyswitch: error: unrecognized arguments: {other}");
                return 2;
            }
        }
    }
    run(hidden, wants_diagnose, no_engine)
}

#[cfg(target_os = "macos")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn run(hidden: bool, wants_diagnose: bool, no_engine: bool) -> i32 {
    crate::desktop_app::install_platform();
    ks_config::logsetup::configure_logging(None);
    if wants_diagnose {
        return diagnose();
    }
    crate::desktop_app::run(hidden, no_engine)
}

#[cfg(target_os = "macos")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn finish_update(arguments: &[String]) -> i32 {
    if crate::macos_update::Finish::parse(arguments).is_some() {
        crate::desktop_app::install_platform();
        ks_config::logsetup::configure_logging(None);
    }
    let files = crate::macos_update::UpdateFiles::new(&ks_config::config::data_dir());
    crate::macos_update::finish_main(&crate::macos_update::SystemCommands, &files, arguments, std::process::id())
}

#[cfg(not(target_os = "macos"))]
fn finish_update(_arguments: &[String]) -> i32 {
    eprintln!("This build runs only on macOS");
    1
}

#[cfg(not(target_os = "macos"))]
fn run(_hidden: bool, wants_diagnose: bool, _no_engine: bool) -> i32 {
    if wants_diagnose {
        return diagnose();
    }
    eprintln!("This build runs only on macOS");
    1
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn cli_flags_behave_cleanly() {
        assert_eq!(main(&["--version".to_owned()]), 0);
        assert_eq!(main(&["-h".to_owned()]), 0);
        assert_eq!(main(&["--help".to_owned()]), 0);
        assert_eq!(main(&["--unknown".to_owned()]), 2);
    }
}
