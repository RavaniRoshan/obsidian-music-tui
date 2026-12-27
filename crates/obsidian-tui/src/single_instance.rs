use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

/// Holds the primary instance's Unix socket; removing it on drop releases the lock.
pub struct InstanceLock {
    path: PathBuf,
    listener: UnixListener,
}

impl InstanceLock {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Waits for a command message from a second invocation (one argument per line; "OPEN\n" ends it).
    pub async fn next_message(&self) -> std::io::Result<Vec<String>> {
        let (stream, _) = self.listener.accept().await?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        let mut args: Vec<String> = Vec::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line).await?;
            if n == 0 {
                break;
            }
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed == "OPEN" {
                break;
            }
            args.push(trimmed.to_string());
        }
        Ok(args)
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub enum AcquireResult {
    Primary(InstanceLock),
    Secondary,
}

async fn try_bind(path: &Path) -> std::io::Result<UnixListener> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match UnixListener::bind(path) {
        Ok(listener) => Ok(listener),
        Err(err) => {
            if err.kind() == std::io::ErrorKind::AddrInUse {
                // Stale socket file (no live listener): remove and retry once.
                std::fs::remove_file(path)?;
                UnixListener::bind(path)
            } else {
                Err(err)
            }
        }
    }
}

/// Acquires the single-instance lock. If another instance is listening, sends `args` to it and
/// returns `Secondary`.
pub async fn acquire(path: &Path, args: &[String]) -> std::io::Result<AcquireResult> {
    if path.exists() {
        if send_to_existing(path, args).await.is_ok() {
            return Ok(AcquireResult::Secondary);
        }
        // Stale socket; remove and bind.
        let _ = std::fs::remove_file(path);
    }
    match UnixListener::bind(path) {
        Ok(listener) => Ok(AcquireResult::Primary(InstanceLock {
            path: path.to_path_buf(),
            listener,
        })),
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
            if send_to_existing(path, args).await.is_ok() {
                Ok(AcquireResult::Secondary)
            } else {
                let listener = try_bind(path).await?;
                Ok(AcquireResult::Primary(InstanceLock {
                    path: path.to_path_buf(),
                    listener,
                }))
            }
        }
        Err(err) => Err(err),
    }
}

/// Sends arguments to the running primary instance.
pub async fn send_to_existing(path: &Path, args: &[String]) -> std::io::Result<()> {
    let mut stream = tokio::net::UnixStream::connect(path).await?;
    for arg in args {
        stream.write_all(arg.as_bytes()).await?;
        stream.write_all(b"\n").await?;
    }
    stream.write_all(b"OPEN\n").await?;
    stream.shutdown().await?;
    Ok(())
}

/// Legacy synchronous helper kept for callers outside the async runtime.
pub fn is_lock_held(path: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(path).is_ok()
}

pub type SharedLock = Arc<InstanceLock>;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn first_instance_is_primary_and_second_sends_args() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instance.sock");
        let first = acquire(&path, &[]).await.unwrap();
        let lock = match first {
            AcquireResult::Primary(lock) => lock,
            AcquireResult::Secondary => panic!("expected primary"),
        };
        let args = vec!["/music/song.mp3".to_string()];
        let second = acquire(&path, &args).await.unwrap();
        assert!(matches!(second, AcquireResult::Secondary));
        let received = lock.next_message().await.unwrap();
        assert_eq!(received, args);
        assert!(path.exists());
        drop(lock);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn stale_socket_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instance.sock");
        std::fs::write(&path, b"stale").unwrap();
        let result = acquire(&path, &["x".to_string()]).await.unwrap();
        assert!(matches!(result, AcquireResult::Primary(_)));
        assert!(path.exists());
    }

    #[tokio::test]
    async fn messages_round_trip_multiple_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instance.sock");
        let res = acquire(&path, &[]).await.unwrap();
        let lock = match res {
            AcquireResult::Primary(lock) => lock,
            _ => panic!("expected primary"),
        };
        send_to_existing(&path, &["--play".to_string(), "song".to_string()])
            .await
            .unwrap();
        let msg = lock.next_message().await.unwrap();
        assert_eq!(msg, vec!["--play".to_string(), "song".to_string()]);
    }
}
