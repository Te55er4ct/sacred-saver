//! Notices when a file is saved, using inotify.

use std::ffi::{CString, OsStr};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

const EVENT: usize = size_of::<libc::inotify_event>();

pub struct Watch {
    fd: OwnedFd,
    name: &'static str,
}

impl Watch {
    /// Watches the folder rather than the file, because editors usually
    /// replace a file instead of writing into it.
    pub fn new(folder: &Path, name: &'static str) -> io::Result<Self> {
        let folder = CString::new(folder.as_os_str().as_bytes())?;
        // SAFETY: plain system calls; the new descriptor is owned from here on.
        unsafe {
            let fd = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let fd = OwnedFd::from_raw_fd(fd);
            if libc::inotify_add_watch(fd.as_raw_fd(), folder.as_ptr(), libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { fd, name })
        }
    }

    pub fn as_raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    /// Reads all waiting events. True if any was about our file.
    pub fn changed(&mut self) -> bool {
        let mut hit = false;
        let mut buf = [0u8; 4096];
        loop {
            // SAFETY: reads at most `buf.len()` bytes into `buf`.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            let Some(mut rest) = usize::try_from(n).ok().filter(|n| *n > 0).map(|n| &buf[..n]) else { return hit };
            while rest.len() >= EVENT {
                // the name's length is the last field of the fixed-size part
                let len = u32::from_ne_bytes(rest[EVENT - 4..EVENT].try_into().expect("four bytes")) as usize;
                let name = rest[EVENT..].get(..len).unwrap_or_default();
                let name = name.split(|b| *b == 0).next().unwrap_or_default();
                hit |= OsStr::from_bytes(name) == self.name;
                rest = rest.get(EVENT + len..).unwrap_or_default();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_only_its_own_file() {
        let dir = std::env::temp_dir().join(format!("sacred-saver-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Watch::new(&dir, "a.conf").unwrap();
        assert!(!w.changed());
        std::fs::write(dir.join("b.conf"), "x").unwrap();
        assert!(!w.changed());
        std::fs::write(dir.join("a.conf"), "x").unwrap();
        assert!(w.changed());
        std::fs::rename(dir.join("b.conf"), dir.join("a.conf")).unwrap();
        assert!(w.changed());
        assert!(!w.changed());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
