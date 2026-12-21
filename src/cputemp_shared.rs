//! Passaggio della temperatura dal sensore (amministratore) a dashboard e pannello (utente
//! normale): 8 byte di memoria condivisa, che solo il sensore può scrivere.

use std::io::{Error, Result};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::Foundation::{INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE,
    UnmapViewOfFile,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

/// Il numero finale va cambiato se cambia il formato del dato.
const NAME: &str = r"Local\usb-screen-cputemp-1";
/// Controllo completo a SYSTEM e amministratori, sola lettura agli utenti collegati.
const SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GR;;;IU)";
/// Oltre questa età il valore non conta più (sensore fermo).
const MAX_AGE_MS: u32 = 5000;

/// Vista della memoria condivisa; resta valida anche dopo aver chiuso l'handle.
struct View(*const AtomicU64);

impl View {
    fn map(section: &OwnedHandle, access: u32) -> Result<Self> {
        let view = unsafe { MapViewOfFile(section.as_raw_handle(), access, 0, 0, 8) };
        if view.Value.is_null() { Err(Error::last_os_error()) } else { Ok(Self(view.Value as *const AtomicU64)) }
    }

    fn cell(&self) -> &AtomicU64 {
        unsafe { &*self.0 }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.0 as *mut _ }) };
    }
}

/// Lato sensore.
pub struct Publisher {
    view: View,
    _section: OwnedHandle,
}

impl Publisher {
    pub fn new() -> Result<Self> {
        unsafe {
            let mut sd = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(SDDL).as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) == 0 {
                return Err(Error::last_os_error());
            }
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
            let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 8, wide(NAME).as_ptr());
            // Prima di LocalFree, che può cambiare l'ultimo errore.
            let error = Error::last_os_error();
            LocalFree(sd);
            if handle.is_null() {
                return Err(error);
            }
            let section = OwnedHandle::from_raw_handle(handle);
            Ok(Self { view: View::map(&section, FILE_MAP_WRITE)?, _section: section })
        }
    }

    pub fn publish(&self, celsius: f32) {
        self.view.cell().store(pack(celsius, now()), Ordering::Relaxed);
    }
}

/// Lato dashboard: si collega da solo quando il sensore parte, anche dopo.
#[derive(Default)]
pub struct Reader(Option<View>);

impl Reader {
    /// `None` se il sensore non è attivo.
    pub fn read(&mut self) -> Option<f32> {
        if self.0.is_none() {
            self.0 = open().ok();
        }
        let value = self.0.as_ref().and_then(|v| unpack(v.cell().load(Ordering::Relaxed), now()));
        if value.is_none() {
            // Si stacca, così un sensore riavviato viene cercato di nuovo.
            self.0 = None;
        }
        value
    }
}

fn open() -> Result<View> {
    let handle = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide(NAME).as_ptr()) };
    if handle.is_null() {
        return Err(Error::last_os_error());
    }
    View::map(&unsafe { OwnedHandle::from_raw_handle(handle) }, FILE_MAP_READ)
}

fn now() -> u32 {
    unsafe { GetTickCount64() as u32 }
}

/// Valore e istante in un solo intero: chi legge non li vede mai spaiati.
fn pack(celsius: f32, now: u32) -> u64 {
    u64::from(now) << 32 | u64::from(celsius.to_bits())
}

fn unpack(raw: u64, now: u32) -> Option<f32> {
    let celsius = f32::from_bits(raw as u32);
    let age = now.wrapping_sub((raw >> 32) as u32);
    (raw != 0 && age <= MAX_AGE_MS && celsius.is_finite()).then_some(celsius)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valore_recente_o_scaduto() {
        assert_eq!(unpack(0, 100), None);
        assert_eq!(unpack(pack(61.5, 1000), 6000), Some(61.5));
        assert_eq!(unpack(pack(61.5, 1000), 6001), None);
        // Il contatore a 32 bit riparte da zero ogni 49 giorni.
        assert_eq!(unpack(pack(61.5, u32::MAX), 10), Some(61.5));
        assert_eq!(unpack(pack(f32::NAN, 1000), 1000), None);
    }
}
