use std::fs;
use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::constants::STAMP_RETRY;

fn second_of(path: &Path) -> io::Result<u64> {
    let time = fs::metadata(path)?.modified()?;
    Ok(time
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs())
}

fn wait_past_mtime(path: &Path) -> io::Result<()> {
    let since_epoch = |time: SystemTime| time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let next = Duration::from_secs(since_epoch(fs::metadata(path)?.modified()?).as_secs() + 1);
    loop {
        let left = next.saturating_sub(since_epoch(SystemTime::now()));
        if left.is_zero() {
            return Ok(());
        }
        thread::sleep(left);
    }
}

pub fn write_later(path: &Path, mut write: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    if !path.is_file() {
        return write();
    }
    let before = second_of(path)?;
    wait_past_mtime(path)?;
    loop {
        write()?;
        if second_of(path)? > before {
            return Ok(());
        }
        thread::sleep(STAMP_RETRY);
    }
}

pub fn write(path: &Path, text: &str) -> io::Result<()> {
    if !path.is_file() {
        return fs::write(path, text);
    }
    let before = second_of(path)?;
    fs::write(path, text)?;
    while second_of(path)? <= before {
        thread::sleep(STAMP_RETRY);
        fs::write(path, text)?;
    }
    Ok(())
}
