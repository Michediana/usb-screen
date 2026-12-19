//! Arresto pulito e istanza unica tramite un evento Windows con nome.
//!
//! Chiudere il programma di forza mentre invia un'immagine lascia lo schermo a metà
//! ricezione e il firmware si blocca finché non si ricollega il cavo. Per questo
//! l'arresto (`usb-screen stop`, Ctrl+C, chiusura della console) imposta l'evento e il
//! ciclo principale esce solo tra un fotogramma e l'altro.

use std::ptr::null;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::Win32::System::Threading::{CreateEventW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE};

const EVENT_NAME: &str = "usb-screen-dashboard-stop";

/// Handle dell'evento, letto dal gestore di Ctrl+C (che gira su un altro thread).
static EVENT: AtomicUsize = AtomicUsize::new(0);

pub struct Shutdown {
    event: HANDLE,
}

impl Shutdown {
    /// Crea l'evento e aggancia Ctrl+C. `None` se un'altra istanza è già in esecuzione.
    pub fn install() -> Option<Self> {
        let name = wide(EVENT_NAME);
        unsafe {
            let event = CreateEventW(null(), 1, 0, name.as_ptr());
            if event.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(event);
                return None;
            }
            EVENT.store(event as usize, Ordering::SeqCst);
            SetConsoleCtrlHandler(Some(on_ctrl), 1);
            Some(Self { event })
        }
    }

    /// Attende fino a `timeout`; `true` se nel frattempo è stato chiesto l'arresto.
    pub fn wait(&self, timeout: Duration) -> bool {
        unsafe { WaitForSingleObject(self.event, timeout.as_millis() as u32) == WAIT_OBJECT_0 }
    }

    /// Per attendere l'arresto insieme ad altri eventi (vedi `standby`).
    pub(crate) fn event(&self) -> HANDLE {
        self.event
    }
}

impl Drop for Shutdown {
    /// Chiudendo l'ultimo handle l'evento con nome sparisce: da qui in poi `is_running`
    /// risponde `false` e può partire una nuova istanza.
    fn drop(&mut self) {
        EVENT.store(0, Ordering::SeqCst);
        unsafe { CloseHandle(self.event) };
    }
}

/// Chiede l'arresto all'istanza in esecuzione. `false` se non ce n'è nessuna.
pub fn request_stop() -> bool {
    let name = wide(EVENT_NAME);
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if event.is_null() {
            return false;
        }
        SetEvent(event);
        CloseHandle(event);
        true
    }
}

/// `true` se c'è un'istanza in esecuzione (l'evento esiste finché il processo è vivo).
pub fn is_running() -> bool {
    let name = wide(EVENT_NAME);
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if event.is_null() {
            return false;
        }
        CloseHandle(event);
        true
    }
}

unsafe extern "system" fn on_ctrl(_ctrl_type: u32) -> i32 {
    unsafe { SetEvent(EVENT.load(Ordering::SeqCst) as HANDLE) };
    // Gestito: il ciclo principale esce da solo dopo il fotogramma in corso.
    1
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
