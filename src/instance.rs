//! One window per data directory and port: a later launch hands its files to the running one.

use anyhow::{Context, Result};
use std::{
    ffi::OsString,
    fs::{File, TryLockError},
    io::{Read, Write},
    net::Shutdown,
    os::{
        fd::AsRawFd,
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{DirBuilderExt, OpenOptionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

// Covers a running instance that is still starting its engine and has not accepted yet.
const HAND_OVER: Duration = Duration::from_secs(10);
const RECEIVE: Duration = Duration::from_secs(5);
const MAX_MESSAGE: u64 = 4 * 1024 * 1024;
const ACCEPTED: u8 = 1;

pub(crate) enum Launch {
    /// Open a window. `None` when this launch cannot be reached by later ones.
    Open(Option<Primary>),
    /// The running window took the files.
    HandedOver,
}

pub(crate) struct Primary {
    // The kernel drops the lock when the process ends, so a crash never leaves it held.
    lock: File,
    listener: UnixListener,
}

pub(crate) fn claim(root: &Path, port: u16, files: &[PathBuf]) -> Result<Launch> {
    // Port 0 asks for any free port, which can only mean a separate instance.
    if port == 0 {
        return Ok(Launch::Open(None));
    }
    // Only this user may reach the socket.
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(root.join(format!("instance-{port}.lock")))?;
    // Socket addresses hold about 100 bytes; going through an open directory fits any data path.
    let dir = File::open(root)?;
    let socket = PathBuf::from(format!(
        "/proc/self/fd/{}/instance-{port}.sock",
        dir.as_raw_fd()
    ));
    let deadline = Instant::now() + HAND_OVER;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(_)) => return Ok(Launch::Open(None)),
        }
        match hand_over(&socket, files) {
            Ok(()) => return Ok(Launch::HandedOver),
            // The holder may not be listening yet, or may be exiting and about to free the lock.
            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                return Err(error).context("AeroFile is already running but did not respond");
            }
        }
    }
    // Holding the lock proves that any socket left here belongs to a process that ended.
    let _ = std::fs::remove_file(&socket);
    // Without a socket the lock is released too, so that later launches do not wait on a
    // window they cannot reach.
    Ok(Launch::Open(
        UnixListener::bind(&socket)
            .ok()
            .map(|listener| Primary { lock, listener }),
    ))
}

fn hand_over(socket: &Path, files: &[PathBuf]) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_write_timeout(Some(HAND_OVER))?;
    stream.set_read_timeout(Some(HAND_OVER))?;
    // NUL cannot occur in a path, and every path is terminated so a cut-off one is dropped.
    for file in files {
        stream.write_all(file.as_os_str().as_bytes())?;
        stream.write_all(&[0])?;
    }
    stream.shutdown(Shutdown::Write)?;
    stream.read_exact(&mut [0])
}

impl Primary {
    /// Calls `open` once per later launch, with an empty list when it named no files.
    pub(crate) fn serve(self, mut open: impl FnMut(Vec<PathBuf>) + Send + 'static) {
        thread::spawn(move || {
            let _lock = self.lock;
            for stream in self.listener.incoming() {
                let Ok(mut stream) = stream else {
                    thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let Ok(files) = receive(&mut stream) else {
                    continue;
                };
                open(files);
                let _ = stream.write_all(&[ACCEPTED]);
            }
        });
    }
}

fn receive(stream: &mut UnixStream) -> std::io::Result<Vec<PathBuf>> {
    stream.set_read_timeout(Some(RECEIVE))?;
    let mut message = Vec::new();
    stream.take(MAX_MESSAGE).read_to_end(&mut message)?;
    Ok(message
        .split_inclusive(|&byte| byte == 0)
        .filter_map(|part| part.strip_suffix(&[0]))
        .map(|path| OsString::from_vec(path.to_vec()).into())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn primary(root: &Path, port: u16) -> Primary {
        match claim(root, port, &[]).unwrap() {
            Launch::Open(Some(primary)) => primary,
            _ => panic!("expected to open a reachable window"),
        }
    }

    // AERO-35: a second launch with none, one and several files reaches the running window.
    #[test]
    fn later_launches_hand_their_files_to_the_running_window() {
        let dir = tempfile::tempdir().unwrap();
        let (send, receive) = mpsc::channel();
        primary(dir.path(), 41735).serve(move |files| send.send(files).unwrap());
        let odd = OsString::from_vec(b"/tmp/not utf-8 \xff\nsecond line".to_vec());
        for files in [
            vec![],
            vec![PathBuf::from("/tmp/one file.txt")],
            vec![PathBuf::from("/tmp/a"), odd.into(), PathBuf::from("/tmp/c")],
        ] {
            assert!(matches!(
                claim(dir.path(), 41735, &files).unwrap(),
                Launch::HandedOver
            ));
            assert_eq!(receive.try_recv().unwrap(), files);
        }
    }

    // AERO-35: opening files still works after a crash left the socket file behind.
    #[test]
    fn a_crashed_window_does_not_block_the_next_launch() {
        let dir = tempfile::tempdir().unwrap();
        drop(primary(dir.path(), 41735));
        assert!(dir.path().join("instance-41735.sock").exists());
        primary(dir.path(), 41735);
    }

    // AERO-35: a data directory deeper than a socket address can name still works.
    #[test]
    fn a_long_data_path_stays_reachable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("d".repeat(120));
        primary(&root, 41735).serve(|_| {});
        assert!(matches!(
            claim(&root, 41735, &[]).unwrap(),
            Launch::HandedOver
        ));
    }

    // AERO-35: AEROFILE_PORT still starts a deliberate second instance.
    #[test]
    fn another_port_is_a_separate_instance() {
        let dir = tempfile::tempdir().unwrap();
        let _running = primary(dir.path(), 41735);
        primary(dir.path(), 41999);
    }
}
