//! Minimal, privacy-safe application lifecycle logger (`keyswitch-ua.log`).
//!
//! Only records startup, shutdown, and backend errors — never typed text, keystrokes, or clipboard contents.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use ks_cast::To as _;

use crate::config::data_dir;
use crate::constants::DEFAULT_LOG_ROTATION;

pub const LOG_FILE_NAME: &str = "keyswitch-ua.log";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug = 10,
    Info = 20,
    Warning = 30,
    Error = 40,
}

impl Level {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warning => "WARNING",
            Level::Error => "ERROR",
        }
    }
}

struct Sink {
    path: PathBuf,
    file: Option<File>,
    max_bytes: u64,
    backups: u64,
    min_level: Level,
}

static CLOCK: Mutex<Option<fn() -> LocalTime>> = Mutex::new(None);
static PLATFORM: Mutex<Option<String>> = Mutex::new(None);
static SINK: Mutex<Option<Sink>> = Mutex::new(None);

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn set_local_clock(clock: fn() -> LocalTime) {
    *locked(&CLOCK) = Some(clock);
}

pub fn set_platform_description(description: &str) {
    *locked(&PLATFORM) = Some(description.to_owned());
}

#[must_use]
pub fn utc_time(unix_milliseconds: i64) -> LocalTime {
    let seconds = unix_milliseconds.div_euclid(1000);
    let millisecond = unix_milliseconds.rem_euclid(1000).to::<u32>();
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1).to::<u32>();
    let month = (if month_index < 10 { month_index + 3 } else { month_index - 9 }).to::<u32>();
    let year = (year_of_era + era * 400 + i64::from(month <= 2)).to::<i32>();
    LocalTime {
        year,
        month,
        day,
        hour: (rest / 3600).to::<u32>(),
        minute: (rest % 3600 / 60).to::<u32>(),
        second: (rest % 60).to::<u32>(),
        millisecond,
    }
}

#[must_use]
pub fn utc_now() -> LocalTime {
    let milliseconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |after| after.as_millis().to::<i64>());
    utc_time(milliseconds)
}

#[must_use]
pub fn local_time() -> LocalTime {
    let clock = *locked(&CLOCK);
    match clock {
        Some(clock) => clock(),
        None => utc_now(),
    }
}

#[must_use]
pub fn log_file_path() -> PathBuf {
    data_dir().join(LOG_FILE_NAME)
}

pub fn configure_logging(path: Option<PathBuf>) {
    let path = path.unwrap_or_else(log_file_path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    let (max_bytes, backups) = DEFAULT_LOG_ROTATION;
    *locked(&SINK) = Some(Sink { path, file, max_bytes, backups, min_level: Level::Info });
    let platform = locked(&PLATFORM).clone().unwrap_or_else(|| format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH));
    info("keyswitch.startup", &format!("KeySwitch UA {VERSION} started on {platform}"));
}

fn rotate(sink: &mut Sink) {
    sink.file = None;
    for index in (1..=sink.backups).rev() {
        let from = if index == 1 {
            sink.path.clone()
        } else {
            PathBuf::from(format!("{}.{}", sink.path.display(), index - 1))
        };
        let to = PathBuf::from(format!("{}.{}", sink.path.display(), index));
        if Path::new(&from).exists() {
            let _ = std::fs::rename(&from, &to);
        }
    }
    sink.file = OpenOptions::new().create(true).write(true).truncate(true).open(&sink.path).ok();
}

pub fn log(level: Level, logger: &str, message: &str) {
    let mut guard = locked(&SINK);
    let Some(sink) = guard.as_mut() else {
        return;
    };
    if level < sink.min_level {
        return;
    }
    let t = local_time();
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02},{:03} {VERSION} {} {logger}: {message}\n",
        t.year, t.month, t.day, t.hour, t.minute, t.second, t.millisecond, level.name()
    );
    if let Some(file) = sink.file.as_ref()
        && let Ok(meta) = file.metadata()
        && meta.len() > 0
        && meta.len().saturating_add(line.len().to::<u64>()) >= sink.max_bytes
    {
        rotate(sink);
    }
    if let Some(file) = sink.file.as_mut() {
        let _ = file.write_all(line.as_bytes());
        let _ = file.flush();
    }
}

pub fn debug(logger: &str, message: &str) {
    log(Level::Debug, logger, message);
}

pub fn info(logger: &str, message: &str) {
    log(Level::Info, logger, message);
}

pub fn warning(logger: &str, message: &str) {
    log(Level::Warning, logger, message);
}

pub fn error(logger: &str, message: &str) {
    log(Level::Error, logger, message);
}
