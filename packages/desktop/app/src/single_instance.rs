//! One Alloy per user (`app.requestSingleInstanceLock` and `second-instance`).
//! The first launch takes a lock in the data folder and listens on a local
//! socket beside it, a named pipe on Windows. A later launch sends its request
//! there and exits.
//!
//! The data folder holds the lock, as Electron's profile did, so a separate
//! data folder (a portable or test setup) runs its own instance.

use std::path::Path;

use alloy_desktop::runtime::CaptureAction;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use crate::runtime;

/// What a launch asks the running app for.
#[derive(Clone, Copy, Debug)]
pub enum Request {
    /// Show the window.
    Show,
    /// Save a capture without showing anything.
    Action(CaptureAction),
}

impl Request {
    fn encode(self) -> &'static str {
        match self {
            Request::Show => "show\n",
            Request::Action(CaptureAction::Clip) => "action clip\n",
            Request::Action(CaptureAction::Screenshot) => "action screenshot\n",
        }
    }

    /// A line from another launch. Anything else asks for the window, as an
    /// unrecognized lock payload does in Electron.
    fn decode(line: &str) -> Request {
        line.trim()
            .strip_prefix("action ")
            .and_then(CaptureAction::parse)
            .map_or(Request::Show, Request::Action)
    }
}

/// The result of claiming the instance.
pub enum Instance {
    /// This process runs the app; requests from later launches arrive here.
    Primary(UnboundedReceiver<Request>),
    /// The running app took the request; this process should exit.
    Forwarded,
}

/// Claims the single instance for `data_dir`, or hands `request` to the app
/// that holds it. When neither works the app runs without the lock, as a
/// missing lock should not keep Alloy from starting.
pub fn claim(data_dir: &Path, request: Request) -> Instance {
    let (sender, receiver) = unbounded();
    match platform::claim(data_dir, request, sender) {
        Ok(true) => Instance::Primary(receiver),
        Ok(false) => Instance::Forwarded,
        Err(error) => {
            eprintln!("Could not check for a running Alloy: {error}");
            Instance::Primary(receiver)
        }
    }
}

fn deliver(line: &str, sender: &UnboundedSender<Request>) {
    let _ = sender.unbounded_send(Request::decode(line));
}

#[cfg(unix)]
mod platform {
    use std::fs::{self, File, OpenOptions, TryLockError};
    use std::io::{self, Write};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    use futures::channel::mpsc::UnboundedSender;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::UnixListener;

    use super::{Request, deliver, runtime};

    /// Held for the life of the process; the OS drops the lock on exit.
    static LOCK: OnceLock<File> = OnceLock::new();
    /// A second launch can start while the first is still binding its
    /// socket, so it retries for this long.
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

    pub fn claim(
        data_dir: &Path,
        request: Request,
        sender: UnboundedSender<Request>,
    ) -> io::Result<bool> {
        fs::create_dir_all(data_dir)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data_dir.join("instance.lock"))?;
        let socket = data_dir.join("instance.sock");
        match lock.try_lock() {
            Ok(()) => {
                let _ = LOCK.set(lock);
                // A socket left by a crashed instance blocks the bind.
                let _ = fs::remove_file(&socket);
                let listener = {
                    let _enter = runtime::handle().enter();
                    UnixListener::bind(&socket)?
                };
                runtime::detach(listen(listener, sender));
                Ok(true)
            }
            Err(TryLockError::WouldBlock) => {
                forward(&socket, request)?;
                Ok(false)
            }
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    fn forward(socket: &Path, request: Request) -> io::Result<()> {
        let started = Instant::now();
        loop {
            match UnixStream::connect(socket) {
                Ok(mut stream) => return stream.write_all(request.encode().as_bytes()),
                Err(error) if started.elapsed() >= CONNECT_TIMEOUT => return Err(error),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    async fn listen(listener: UnixListener, sender: UnboundedSender<Request>) {
        loop {
            let stream = match listener.accept().await {
                Ok((stream, _)) => stream,
                Err(error) => {
                    log::warn!("The instance socket stopped accepting: {error}");
                    return;
                }
            };
            let sender = sender.clone();
            runtime::detach(async move {
                let mut line = String::new();
                if BufReader::new(stream).read_line(&mut line).await.is_ok() {
                    deliver(&line, &sender);
                }
            });
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::path::Path;
    use std::time::{Duration, Instant};

    use futures::channel::mpsc::UnboundedSender;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};

    use super::{Request, deliver, runtime};

    const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

    /// Pipe names are machine-wide, so the name carries the data folder.
    fn pipe_name(data_dir: &Path) -> String {
        // FNV-1a: stable across builds, unlike std's hasher.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in data_dir.to_string_lossy().to_lowercase().bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        format!(r"\\.\pipe\dev.zekurio.alloy-{hash:016x}")
    }

    pub fn claim(
        data_dir: &Path,
        request: Request,
        sender: UnboundedSender<Request>,
    ) -> io::Result<bool> {
        let name = pipe_name(data_dir);
        let first = {
            let _enter = runtime::handle().enter();
            // The first pipe instance is the lock: creating it fails while
            // another process owns the name.
            ServerOptions::new().first_pipe_instance(true).create(&name)
        };
        match first {
            Ok(server) => {
                runtime::detach(listen(name, server, sender));
                Ok(true)
            }
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                runtime::handle().block_on(forward(&name, request))?;
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    async fn forward(name: &str, request: Request) -> io::Result<()> {
        let started = Instant::now();
        loop {
            match ClientOptions::new().open(name) {
                Ok(mut client) => {
                    client.write_all(request.encode().as_bytes()).await?;
                    return client.flush().await;
                }
                Err(error) if started.elapsed() >= CONNECT_TIMEOUT => return Err(error),
                // Busy (every instance taken) or not created yet.
                Err(_) => {}
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn listen(name: String, mut server: NamedPipeServer, sender: UnboundedSender<Request>) {
        loop {
            if let Err(error) = server.connect().await {
                log::warn!("The instance pipe stopped accepting: {error}");
                return;
            }
            let connected = server;
            server = match ServerOptions::new().create(&name) {
                Ok(next) => next,
                Err(error) => {
                    log::warn!("Could not reopen the instance pipe: {error}");
                    return;
                }
            };
            let sender = sender.clone();
            runtime::detach(async move {
                let mut line = String::new();
                if BufReader::new(connected).read_line(&mut line).await.is_ok() {
                    deliver(&line, &sender);
                }
            });
        }
    }
}
