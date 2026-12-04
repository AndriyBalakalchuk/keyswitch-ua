//! Linux application entry point: command-line parsing, `--diagnose`, Wayland input helper, and backend factories.

use std::path::PathBuf;
use std::sync::Arc;

use ks_backend::InputBackend;
use ks_config::logsetup;
use ks_text::pyjson::{Indent, JsonOptions, json_dumps};
use serde_json::json;

use crate::atspi_bus;
use crate::atspi_context::AtspiSelectionReader;
use crate::wayland_desktop::wayland_session_active;
use crate::x11_backend::{ProcessForWindow, SelectionFactory, X11Backend};
use crate::x11_native;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const USAGE: &str = "usage: keyswitch [-h] [--hidden] [--diagnose] [--enable-wayland-input] [--disable-wayland-input] [--version]\n";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arguments {
    pub hidden: bool,
    pub diagnose: bool,
    pub no_engine: bool,
    pub enable_wayland_input: bool,
    pub disable_wayland_input: bool,
    pub wayland_input_helper: Option<i32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Run(Arguments),
    Exit { code: i32, stdout: String, stderr: String },
}

#[must_use]
pub fn parse_arguments(arguments: &[String]) -> Parsed {
    let mut parsed = Arguments::default();
    let mut idx = 0;
    while idx < arguments.len() {
        let arg = &arguments[idx];
        idx += 1;
        if let Some(rest) = arg.strip_prefix("--wayland-input-helper=") {
            match rest.parse::<i32>() {
                Ok(fd) => parsed.wayland_input_helper = Some(fd),
                Err(_) => {
                    return Parsed::Exit {
                        code: 2,
                        stdout: String::new(),
                        stderr: format!("{USAGE}keyswitch: error: invalid --wayland-input-helper: {rest}\n"),
                    };
                }
            }
            continue;
        }
        match arg.as_str() {
            "-h" | "--help" => {
                return Parsed::Exit {
                    code: 0,
                    stdout: format!("{USAGE}\nKeySwitch UA — перемикання розкладки EN/UA/RU (X11 / Wayland)\n"),
                    stderr: String::new(),
                };
            }
            "--version" => {
                return Parsed::Exit { code: 0, stdout: format!("KeySwitch UA {VERSION}\n"), stderr: String::new() };
            }
            "--hidden" => parsed.hidden = true,
            "--diagnose" => parsed.diagnose = true,
            "--no-engine" => parsed.no_engine = true,
            "--enable-wayland-input" => parsed.enable_wayland_input = true,
            "--disable-wayland-input" => parsed.disable_wayland_input = true,
            "--wayland-input-helper" => {
                let next = arguments.get(idx).and_then(|s| s.parse::<i32>().ok());
                idx += 1;
                match next {
                    Some(fd) => parsed.wayland_input_helper = Some(fd),
                    None => {
                        return Parsed::Exit {
                            code: 2,
                            stdout: String::new(),
                            stderr: format!("{USAGE}keyswitch: error: --wayland-input-helper requires fd\n"),
                        };
                    }
                }
            }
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
pub fn resource_dir() -> PathBuf {
    if let Some(over) = std::env::var_os("KEYSWITCH_RESOURCES").filter(|v| !v.is_empty()) {
        return PathBuf::from(over);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        for candidate in [parent.join("resources"), parent.join("keyswitch/resources")] {
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    let system_dir = PathBuf::from("/usr/lib/keyswitch/resources");
    if system_dir.is_dir() { system_dir } else { PathBuf::from("resources") }
}

#[must_use]
pub fn selection_factory() -> SelectionFactory {
    Box::new(|process_for_window: ProcessForWindow| {
        Box::new(AtspiSelectionReader::new(
            Box::new(|| {
                atspi_bus::connect().map(|api| {
                    let boxed: Box<dyn crate::atspi_context::AtspiApi> = Box::new(api);
                    boxed
                })
            }),
            process_for_window,
        ))
    })
}

#[must_use]
pub fn new_backend() -> Arc<X11Backend> {
    Arc::new(X11Backend::new(Box::new(x11_native::connect), Some(selection_factory())))
}

#[must_use]
pub fn diagnose() -> i32 {
    let desktop = crate::desktop_backend::new_desktop_backend();
    let probe = desktop.input.probe();
    let report = json!({
        "keyswitch_ua": VERSION,
        "available": probe.available,
        "session_type": probe.session_type,
        "wayland": desktop.wayland,
        "display": probe.display,
        "layout_codes": desktop.input.layout_codes(),
        "current_group": probe.current_group,
        "error": probe.error,
    });
    let options = JsonOptions { ensure_ascii: false, indent: Some(Indent::Spaces(2)), ..JsonOptions::default() };
    println!("{}", json_dumps(&report, &options));
    desktop.input.close();
    i32::from(!probe.available)
}

#[must_use]
pub fn main(arguments: &[String]) -> i32 {
    let args = match parse_arguments(arguments) {
        Parsed::Exit { code, stdout, stderr } => {
            if !stdout.is_empty() {
                print!("{stdout}");
            }
            if !stderr.is_empty() {
                eprint!("{stderr}");
            }
            return code;
        }
        Parsed::Run(args) => args,
    };

    if let Some(socket) = args.wayland_input_helper {
        return crate::wayland_native::run_wayland_input_helper(socket);
    }
    if args.enable_wayland_input {
        return i32::from(!crate::wayland_access::enable_wayland_input());
    }
    if args.disable_wayland_input {
        return i32::from(!crate::wayland_access::disable_wayland_input());
    }

    crate::platform::install_platform();
    logsetup::configure_logging(None);
    if args.diagnose {
        return diagnose();
    }
    let _ = wayland_session_active();
    crate::gtk_app::run(args.hidden, args.no_engine)
}
