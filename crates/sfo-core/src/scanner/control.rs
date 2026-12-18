//! Kontrol konkurensi untuk pause, resume, dan cancel pemindaian (`ScanControl`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// Status hasil pemeriksaan kontrol di antara berkas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlState {
    /// Lanjutkan memproses berkas berikutnya.
    Continue,
    /// Pemindaian dibatalkan; hentikan setelah berkas saat ini selesai.
    Cancelled,
}

#[derive(Debug)]
struct ControlInner {
    cancelled: AtomicBool,
    paused: Mutex<bool>,
    condvar: Condvar,
}

/// Pegangan thread-safe untuk mengendalikan pemindaian (pause, resume, cancel).
///
/// Sesuai DESAIN.md bagian 7:
/// - Pengecekan dilakukan di antara berkas agar berkas yang sedang diproses
///   selalu selesai dengan rapi sebelum pemindaian berhenti.
#[derive(Debug, Clone)]
pub struct ScanControl {
    inner: Arc<ControlInner>,
}

impl Default for ScanControl {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanControl {
    /// Membuat `ScanControl` baru dalam keadaan berjalan (tidak pause, tidak cancel).
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ControlInner {
                cancelled: AtomicBool::new(false),
                paused: Mutex::new(false),
                condvar: Condvar::new(),
            }),
        }
    }

    /// Menjeda pemindaian sementara hingga `resume()` atau `cancel()` dipanggil.
    pub fn pause(&self) {
        let mut paused = self
            .inner
            .paused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *paused = true;
    }

    /// Melanjutkan pemindaian yang sedang dijeda.
    pub fn resume(&self) {
        let mut paused = self
            .inner
            .paused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *paused = false;
        self.inner.condvar.notify_all();
    }

    /// Membatalkan pemindaian. Jika sedang dijeda, thread pemindai segera dibangunkan
    /// agar bisa keluar dengan rapi setelah berkas saat ini selesai.
    pub fn cancel(&self) {
        self.inner.cancelled.store(true, Ordering::SeqCst);
        let mut paused = self
            .inner
            .paused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *paused = false;
        self.inner.condvar.notify_all();
    }

    /// Mengembalikan `true` jika pemindaian sedang dijeda.
    pub fn is_paused(&self) -> bool {
        let paused = self
            .inner
            .paused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *paused
    }

    /// Mengembalikan `true` jika pemindaian telah dibatalkan.
    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// Memeriksa apakah pemindaian dibatalkan atau dijeda.
    ///
    /// Bila dijeda, memblokir thread sampai `resume()` atau `cancel()` dipanggil.
    pub fn check(&self) -> ControlState {
        if self.is_cancelled() {
            return ControlState::Cancelled;
        }

        let mut paused = self
            .inner
            .paused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *paused && !self.is_cancelled() {
            paused = self
                .inner
                .condvar
                .wait(paused)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }

        if self.is_cancelled() {
            ControlState::Cancelled
        } else {
            ControlState::Continue
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn pause_and_resume_unblocks_worker() {
        let control = ScanControl::new();
        control.pause();
        assert!(control.is_paused());

        let worker_control = control.clone();
        let handle = thread::spawn(move || worker_control.check());

        thread::sleep(Duration::from_millis(30));
        control.resume();

        let state = handle.join().unwrap();
        assert_eq!(state, ControlState::Continue);
        assert!(!control.is_paused());
    }

    #[test]
    fn cancel_while_paused_unblocks_and_returns_cancelled() {
        let control = ScanControl::new();
        control.pause();

        let worker_control = control.clone();
        let handle = thread::spawn(move || worker_control.check());

        thread::sleep(Duration::from_millis(30));
        control.cancel();

        let state = handle.join().unwrap();
        assert_eq!(state, ControlState::Cancelled);
        assert!(control.is_cancelled());
    }
}
