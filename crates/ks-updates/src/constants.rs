//! Manual update check limits and network timeouts.

use std::time::Duration;

/// How long a program of the new version is watched after it has started: an antivirus that judges it late takes its file away
/// in this time.
pub const UPDATE_TRIAL_SETTLE: Duration = Duration::from_secs(5);
/// The longest the installer may unpack the new version for its trial, and the longest that version may take to start: the
/// disk may be slow, and an antivirus reads both first. The old version works meanwhile, so the wait costs the user nothing.
pub const UPDATE_TRIAL_STEP_TIMEOUT: Duration = Duration::from_mins(5);
/// Step at which a program run to its end is looked at again.
pub const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(50);
pub const MAX_RELEASE_JSON_BYTES: usize = 1_000_000;
pub const MAX_ASSET_BYTES: u64 = 300 * 1024 * 1024;
pub const DOWNLOAD_CHUNK_BYTES: usize = 128 * 1024;
/// Network timeout for a single update request.
pub const UPDATE_REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
pub const MAX_RELEASE_NOTES_CHARACTERS: usize = 4000;
pub const PROGRESS_COMPLETE_PERCENT: u64 = 100;
pub const MAX_RESPONSE_HEADER_LINE_BYTES: u64 = 16 * 1024;
pub const MAX_RESPONSE_HEADER_BYTES: usize = 256 * 1024;
