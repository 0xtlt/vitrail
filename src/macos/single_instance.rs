//! Only one Vitrail per user: an exclusive `flock` on a lock file.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

/// Held for the process lifetime; the lock is released when dropped.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
    pub path: PathBuf,
}

#[derive(Debug)]
pub enum AcquireError {
    /// Another Vitrail holds the lock.
    AlreadyRunning,
    Io(io::Error),
}

/// `$TMPDIR/com.thomastastet.vitrail.lock`
pub fn default_lock_path() -> PathBuf {
    std::env::temp_dir().join("com.thomastastet.vitrail.lock")
}

/// Takes the lock at `path` without blocking.
pub fn acquire(path: &Path) -> Result<InstanceLock, AcquireError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(AcquireError::Io)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(AcquireError::Io)?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let err = io::Error::last_os_error();
        return Err(if err.raw_os_error() == Some(libc::EWOULDBLOCK) {
            AcquireError::AlreadyRunning
        } else {
            AcquireError::Io(err)
        });
    }
    Ok(InstanceLock {
        _file: file,
        path: path.to_path_buf(),
    })
}

/// Asks the running instance to show its configurator (it is then safe to exit).
pub fn notify_running_instance() {
    // STUB: NSDistributedNotificationCenter post "com.thomastastet.vitrail.show"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_fails_until_released() {
        let path =
            std::env::temp_dir().join(format!("vitrail-lock-test-{}.lock", std::process::id()));
        let first = acquire(&path).unwrap();
        assert!(matches!(acquire(&path), Err(AcquireError::AlreadyRunning)));
        drop(first);
        let again = acquire(&path).unwrap();
        drop(again);
        let _ = fs::remove_file(&path);
    }
}
