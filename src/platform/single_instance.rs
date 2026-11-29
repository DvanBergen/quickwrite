use std::env;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

const INSTANCE_SOCKET_FILENAME: &str = "quickwrite.instance.sock";
const SOCKET_FILE_MODE: u32 = 0o600;

/// Single-instance Unix socket lock that releases cleanly when QuickWrite exits.
pub struct SingleInstanceGuard {
    socket_path: PathBuf,
    _listener: UnixListener,
}

impl SingleInstanceGuard {
    /// Returns a lock guard for the running QuickWrite instance, or `None` if already running.
    pub fn try_acquire() -> Option<Self> {
        let socket_path = resolve_instance_socket_path();
        if UnixStream::connect(&socket_path).is_ok() {
            return None;
        }

        match fs::remove_file(&socket_path) {
            Ok(()) => {}
            Err(io_error) if io_error.kind() == ErrorKind::NotFound => {}
            Err(_) => return None,
        }

        let listener = UnixListener::bind(&socket_path).ok()?;
        let _ = fs::set_permissions(&socket_path, fs::Permissions::from_mode(SOCKET_FILE_MODE));
        Some(Self {
            socket_path,
            _listener: listener,
        })
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket_path);
    }
}

fn resolve_instance_socket_path() -> PathBuf {
    if let Ok(runtime_dir) = env::var("XDG_RUNTIME_DIR") {
        let trimmed = runtime_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(INSTANCE_SOCKET_FILENAME);
        }
    }
    env::temp_dir().join(INSTANCE_SOCKET_FILENAME)
}
