//! Kebijakan retry untuk berkas yang sedang dikunci di Windows (T4.13).

use std::io;
use std::thread;
use std::time::Duration;

use crate::platform::is_sharing_violation;

/// Jumlah percobaan ulang maksimal untuk berkas terkunci sesuai DESAIN.md bagian 6.4.
pub const DEFAULT_RETRY_ATTEMPTS: usize = 3;
/// Jeda antar percobaan ulang (200 ms).
pub const DEFAULT_RETRY_DELAY: Duration = Duration::from_millis(200);

/// Konfigurasi retry saat menemui error sharing/lock violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Jumlah percobaan ulang tambahan setelah kegagalan pertama (default: 3).
    pub max_retries: usize,
    /// Lama jeda antar percobaan (default: 200 ms).
    pub delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: DEFAULT_RETRY_ATTEMPTS,
            delay: DEFAULT_RETRY_DELAY,
        }
    }
}

impl RetryPolicy {
    /// Menjalankan closure I/O dan mengulang hingga `max_retries` kali jika terjadi
    /// error sharing/lock violation di Windows.
    pub fn run<T, F>(&self, mut op: F) -> io::Result<T>
    where
        F: FnMut() -> io::Result<T>,
    {
        let mut attempt = 0usize;
        loop {
            match op() {
                Ok(val) => return Ok(val),
                Err(err) if is_sharing_violation(&err) && attempt < self.max_retries => {
                    attempt += 1;
                    tracing::debug!(
                        attempt,
                        max_retries = self.max_retries,
                        "berkas terkunci (sharing violation), menunggu sebelum coba lagi"
                    );
                    thread::sleep(self.delay);
                }
                Err(err) => return Err(err),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_matches_spec() {
        let policy = RetryPolicy::default();
        assert_eq!(policy.max_retries, 3);
        assert_eq!(policy.delay, Duration::from_millis(200));
    }

    #[test]
    fn non_sharing_errors_fail_immediately_without_retrying() {
        let policy = RetryPolicy {
            max_retries: 3,
            delay: Duration::from_millis(1),
        };
        let mut calls = 0usize;
        let res: io::Result<()> = policy.run(|| {
            calls += 1;
            Err(io::Error::new(io::ErrorKind::NotFound, "missing"))
        });
        assert!(res.is_err());
        assert_eq!(calls, 1);
    }
}
