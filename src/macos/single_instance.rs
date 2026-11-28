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

/// Posted by a second launch; the running instance shows its configurator.
/// Same name as Vitrail 2.x, so either version can wake the other.
pub const REOPEN_NOTIFICATION: &str = "com.thomastastet.vitrail.openConfigurator";

/// Asks the running instance to show its configurator (it is then safe to exit).
pub fn notify_running_instance() {
    use objc2_foundation::{NSDistributedNotificationCenter, NSString};

    let name = NSString::from_str(REOPEN_NOTIFICATION);
    // SAFETY: no object / user info; the name is a valid NSString.
    unsafe {
        NSDistributedNotificationCenter::defaultCenter()
            .postNotificationName_object_userInfo_deliverImmediately(&name, None, None, true);
    }
}

/// Calls `callback` (main thread) whenever a second launch posts
/// [`REOPEN_NOTIFICATION`]. The observer lives for the process lifetime.
pub fn observe_reopen_notification(callback: impl Fn() + 'static) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_foundation::{
        NSDistributedNotificationCenter, NSNotification, NSOperationQueue, NSString,
    };

    let block = RcBlock::new(move |_note: NonNull<NSNotification>| callback());
    let name = NSString::from_str(REOPEN_NOTIFICATION);
    // SAFETY: the block runs on the main queue only; the center retains it.
    // The token is kept alive on purpose (never removed).
    let token = unsafe {
        NSDistributedNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(&name),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    };
    std::mem::forget(token);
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
