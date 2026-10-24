//! Avvio automatico con Windows tramite la chiave `Run` dell'utente corrente: all'accesso
//! viene lanciato il pannello con `--avvio`, che avvia la dashboard nascosta ed esce.

use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "usb-screen";
pub const FLAG: &str = "--avvio";

/// Comando registrato: il percorso di questo eseguibile tra virgolette, più `--avvio`.
fn command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" {FLAG}", exe.display()))
}

fn registered() -> Option<String> {
    let (key, name) = (wide(RUN_KEY), wide(VALUE_NAME));
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    let err = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as *mut c_void, &mut bytes)
    };
    if err != ERROR_SUCCESS {
        return None;
    }
    // `bytes` comprende il terminatore nullo.
    buf.truncate((bytes as usize / 2).saturating_sub(1));
    Some(String::from_utf16_lossy(&buf))
}

/// Attivo solo se la voce punta a questo eseguibile: se il programma è stato spostato,
/// la voce vecchia non conta e riattivando viene sovrascritta.
pub fn is_enabled() -> bool {
    registered().is_some_and(|r| Some(r) == command())
}

pub fn set_enabled(on: bool) -> Result<(), String> {
    let (key, name) = (wide(RUN_KEY), wide(VALUE_NAME));
    let err = if on {
        let cmd = wide(&command().ok_or("percorso dell'eseguibile non disponibile")?);
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, cmd.as_ptr() as *const c_void, (cmd.len() * 2) as u32)
        }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
            e => e,
        }
    };
    if err == ERROR_SUCCESS { Ok(()) } else { Err(format!("errore del registro {err}")) }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
