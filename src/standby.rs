//! Avviso di standby: prima che il PC si sospenda lo schermo resta acceso con l'ultima
//! immagine, che sembrerebbe ancora valida. Windows avvisa con una callback (senza
//! bisogno di una finestra) e concede circa 2 secondi: la callback sveglia il ciclo
//! principale e aspetta che abbia disegnato l'avviso prima di lasciar proseguire.

use crate::shutdown::Shutdown;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification};
use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND};

/// Tempo massimo per cui la callback trattiene la sospensione (Windows ne concede ~2 s).
const MAX_DELAY_MS: u32 = 1800;

struct Events {
    /// Il PC sta per sospendersi: il ciclo principale deve disegnare l'avviso.
    suspending: HANDLE,
    /// L'avviso è sullo schermo: la sospensione può proseguire.
    ready: HANDLE,
    /// Il PC si è risvegliato.
    resumed: HANDLE,
}

pub struct Standby {
    events: &'static Events,
}

/// Cosa ha interrotto l'attesa tra un fotogramma e l'altro.
pub enum Wake {
    Timeout,
    Stop,
    Suspend,
}

impl Standby {
    /// `None` se la registrazione non riesce: la dashboard funziona lo stesso, senza avviso.
    pub fn install() -> Option<Self> {
        unsafe {
            let event = || CreateEventW(null(), 0, 0, null());
            let events: &'static Events = Box::leak(Box::new(Events { suspending: event(), ready: event(), resumed: event() }));
            if events.suspending.is_null() || events.ready.is_null() || events.resumed.is_null() {
                return None;
            }
            // Windows legge i parametri anche dopo la chiamata: devono vivere quanto il processo.
            let params: &'static mut _ = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
                Callback: Some(on_power),
                Context: events as *const Events as *mut c_void,
            }));
            let mut handle = null_mut();
            let err = PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, params as *mut _ as HANDLE, &mut handle);
            (err == 0).then_some(Self { events })
        }
    }

    /// Come `Shutdown::wait`, ma si sveglia anche quando il PC sta per sospendersi.
    pub fn wait(&self, stop: &Shutdown, timeout: Duration) -> Wake {
        let handles = [stop.event(), self.events.suspending];
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout.as_millis() as u32) } {
            WAIT_OBJECT_0 => Wake::Stop,
            r if r == WAIT_OBJECT_0 + 1 => Wake::Suspend,
            _ => Wake::Timeout,
        }
    }

    /// Da chiamare dopo aver disegnato l'avviso. Attende il risveglio; `false` se nel
    /// frattempo è stato chiesto l'arresto.
    pub fn sleep_until_resumed(&self, stop: &Shutdown) -> bool {
        unsafe {
            SetEvent(self.events.ready);
            let handles = [stop.event(), self.events.resumed];
            WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX) != WAIT_OBJECT_0
        }
    }
}

unsafe extern "system" fn on_power(context: *const c_void, kind: u32, _setting: *const c_void) -> u32 {
    let e = unsafe { &*(context as *const Events) };
    unsafe {
        match kind {
            PBT_APMSUSPEND => {
                // Gli avvisi rimasti da un ciclo precedente non devono valere per questo.
                ResetEvent(e.resumed);
                ResetEvent(e.ready);
                SetEvent(e.suspending);
                WaitForSingleObject(e.ready, MAX_DELAY_MS);
            }
            PBT_APMRESUMEAUTOMATIC => {
                // Se il ciclo principale non ha fatto in tempo a vedere la sospensione,
                // dopo il risveglio non deve più disegnare l'avviso.
                ResetEvent(e.suspending);
                SetEvent(e.resumed);
            }
            _ => {}
        }
    }
    0
}
