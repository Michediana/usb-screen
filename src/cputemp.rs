//! Temperatura delle CPU AMD Ryzen tramite il driver PawnIO (https://pawnio.eu).
//! Serve PawnIO installato e il processo deve girare come amministratore.
//! Si parla col driver solo via IOCTL, senza `PawnIOLib.dll`.

use std::ffi::c_void;
use std::io::{Error, ErrorKind, Result};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

/// Modulo firmato da PawnIO.Modules (vedi `assets/pawnio/README.md`).
const MODULE: &[u8] = include_bytes!("../assets/pawnio/AMDFamily17.bin");

const DEVICE_TYPE: u32 = 41394 << 16;
const IOCTL_LOAD_BINARY: u32 = DEVICE_TYPE | (0x821 << 2);
const IOCTL_EXECUTE_FN: u32 = DEVICE_TYPE | (0x841 << 2);
const FN_NAME_LEN: usize = 32;

/// Registro SMN THM_TCON_CUR_TMP.
const CUR_TMP: u32 = 0x0005_9800;
/// Primo dei registri con la temperatura dei CCD (Zen 2 e Zen 3).
const CCD_TMP: u32 = 0x0005_9954;

pub struct CpuTemp {
    device: OwnedHandle,
    /// Condiviso con HWiNFO, LibreHardwareMonitor ecc.: la lettura SMN usa due accessi PCI
    /// (indice e dato) che non devono mescolarsi con quelli di altri programmi.
    pci_mutex: OwnedHandle,
}

impl CpuTemp {
    pub fn new() -> Result<Self> {
        unsafe {
            let path = wide(r"\\?\GLOBALROOT\Device\PawnIO");
            let handle = CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return Err(Error::last_os_error());
            }
            let device = OwnedHandle::from_raw_handle(handle);

            let mutex = CreateMutexW(null(), 0, wide(r"Global\Access_PCI").as_ptr());
            if mutex.is_null() {
                return Err(Error::last_os_error());
            }
            let pci_mutex = OwnedHandle::from_raw_handle(mutex);

            ioctl(&device, IOCTL_LOAD_BINARY, MODULE, &mut [])?;
            Ok(Self { device, pci_mutex })
        }
    }

    /// Temperatura Tctl in °C. Sul 5800X coincide con Tdie; alcuni modelli (per esempio
    /// 1800X o 2700X) hanno un offset, che qui non viene sottratto.
    pub fn read_celsius(&self) -> Result<f32> {
        Ok(tctl(self.read_smn(CUR_TMP)?))
    }

    /// Temperatura di un CCD in °C, `None` se non è presente (Zen 2 e Zen 3).
    pub fn read_ccd_celsius(&self, ccd: u32) -> Result<Option<f32>> {
        Ok(ccd_temp(self.read_smn(CCD_TMP + ccd * 4)?))
    }

    fn read_smn(&self, register: u32) -> Result<u32> {
        let mut input = [0u8; FN_NAME_LEN + 8];
        let name = b"ioctl_read_smn";
        input[..name.len()].copy_from_slice(name);
        input[FN_NAME_LEN..].copy_from_slice(&u64::from(register).to_le_bytes());
        let mut output = [0u8; 8];

        let mutex = self.pci_mutex.as_raw_handle();
        if !matches!(unsafe { WaitForSingleObject(mutex, 100) }, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return Err(Error::new(ErrorKind::TimedOut, "bus PCI occupato da un altro programma"));
        }
        let result = ioctl(&self.device, IOCTL_EXECUTE_FN, &input, &mut output);
        unsafe { ReleaseMutex(mutex) };

        if result? != output.len() {
            return Err(Error::new(ErrorKind::InvalidData, "risposta incompleta dal driver"));
        }
        Ok(u64::from_le_bytes(output) as u32)
    }
}

/// Bit 31-21 in ottavi di grado; con il range esteso (bit 19, o bit 17-16 entrambi a 1)
/// la scala parte da -49 °C.
fn tctl(raw: u32) -> f32 {
    let temp = (raw >> 21) as f32 * 0.125;
    if raw & (1 << 19) != 0 || raw & 0x3_0000 == 0x3_0000 { temp - 49.0 } else { temp }
}

/// Il bit 11 indica che il CCD è presente e fa parte del valore.
fn ccd_temp(raw: u32) -> Option<f32> {
    let value = raw & 0xFFF;
    (value & 0x800 != 0).then_some(value as f32 * 0.125 - 305.0)
}

fn ioctl(device: &OwnedHandle, code: u32, input: &[u8], output: &mut [u8]) -> Result<usize> {
    let mut returned = 0;
    let ok = unsafe {
        DeviceIoControl(
            device.as_raw_handle(),
            code,
            input.as_ptr() as *const c_void,
            input.len() as u32,
            output.as_mut_ptr() as *mut c_void,
            output.len() as u32,
            &mut returned,
            null_mut(),
        )
    };
    if ok == 0 { Err(Error::last_os_error()) } else { Ok(returned as usize) }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tctl_nei_due_range() {
        assert_eq!(tctl(400 << 21), 50.0);
        assert_eq!(tctl(792 << 21 | 1 << 19), 50.0);
        assert_eq!(tctl(792 << 21 | 0x3_0000), 50.0);
    }

    #[test]
    fn ccd_assente_o_presente() {
        assert_eq!(ccd_temp(0), None);
        assert_eq!(ccd_temp(2840), Some(50.0));
    }
}
