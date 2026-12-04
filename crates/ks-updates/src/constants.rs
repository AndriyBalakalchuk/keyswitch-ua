//! Manual update check limits and network timeouts.

use std::time::Duration;

pub const MAX_RELEASE_JSON_BYTES: usize = 1_000_000;
pub const MAX_ASSET_BYTES: u64 = 300 * 1024 * 1024;
pub const DOWNLOAD_CHUNK_BYTES: usize = 128 * 1024;
/// Network timeout for a single update request.
pub const UPDATE_REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
pub const MAX_RELEASE_NOTES_CHARACTERS: usize = 4000;
pub const PROGRESS_COMPLETE_PERCENT: u64 = 100;
pub const MAX_RESPONSE_HEADER_LINE_BYTES: u64 = 16 * 1024;
pub const MAX_RESPONSE_HEADER_BYTES: usize = 256 * 1024;
