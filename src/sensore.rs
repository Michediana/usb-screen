//! Sensore della temperatura della CPU: un processo a parte, l'unico che gira come
//! amministratore, perché il driver PawnIO lo richiede. Dashboard e pannello leggono il
//! valore da `cputemp_shared` senza privilegi.
//!
//! Lo avvia all'accesso un'attività pianificata, da una copia in `Program Files`: da una
//! cartella scrivibile dall'utente qualsiasi programma potrebbe sostituirla e diventare
//! amministratore. Per lo stesso motivo i percorsi vengono chiesti a Windows e non letti
//! dalle variabili d'ambiente.

use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::ptr::null_mut;
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{fs, io};
use usb_screen::cputemp::CpuTemp;
use usb_screen::cputemp_shared::Publisher;
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, ERROR_SUCCESS};
use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameSamCompatible};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW};

pub const RUN_FLAG: &str = "--sensore";
pub const INSTALL_FLAG: &str = "--installa-sensore";
pub const REMOVE_FLAG: &str = "--rimuovi-sensore";

const TASK: &str = "USB Screen - temperatura CPU";
const PAWNIO_SETUP: &[u8] = include_bytes!("../assets/pawnio/PawnIO_setup.exe");
const PAWNIO_VERSION: [u32; 3] = [2, 2, 0];
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Codici di uscita dei comandi elevati, tradotti in messaggi da `message`.
const FAILED_FILES: u8 = 10;
const FAILED_PAWNIO: u8 = 11;
const FAILED_TASK: u8 = 12;
const NEEDS_REBOOT: u8 = 13;

fn message(code: u32) -> String {
    match u8::try_from(code) {
        Ok(FAILED_FILES) => "temperatura CPU: impossibile aggiornare i file in Program Files".into(),
        Ok(FAILED_PAWNIO) => "temperatura CPU: installazione del driver PawnIO non riuscita".into(),
        Ok(FAILED_TASK) => "temperatura CPU: impossibile configurare l'avvio del sensore".into(),
        Ok(NEEDS_REBOOT) => "temperatura CPU: riavvia il PC per completare l'installazione del driver".into(),
        _ => format!("temperatura CPU: operazione non riuscita (codice {code})"),
    }
}

/// `--sensore`: legge e pubblica una volta al secondo finché l'attività non viene fermata.
pub fn run() -> ExitCode {
    let publisher = match Publisher::new() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Memoria condivisa non disponibile: {e}");
            return ExitCode::FAILURE;
        }
    };
    loop {
        match CpuTemp::new() {
            Ok(sensor) => {
                // Qualche lettura può saltare (bus occupato); se continua, si riapre il driver.
                let mut failures = 0;
                while failures < 5 {
                    match sensor.read_celsius() {
                        Ok(t) => {
                            publisher.publish(t);
                            failures = 0;
                        }
                        Err(_) => failures += 1,
                    }
                    sleep(Duration::from_secs(1));
                }
            }
            Err(e) => eprintln!("Driver PawnIO non disponibile: {e}"),
        }
        sleep(Duration::from_secs(10));
    }
}

/// Il modulo di PawnIO copre le CPU AMD dalla famiglia 17h alla 1Ah (tutti i Ryzen).
pub fn is_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        let v = __cpuid(0);
        let eax = __cpuid(1).eax;
        let family = (eax >> 8 & 0xF) + (eax >> 20 & 0xFF);
        (v.ebx, v.edx, v.ecx) == (0x6874_7541, 0x6974_6E65, 0x444D_4163) && (0x17..=0x1A).contains(&family)
    }
    #[cfg(not(target_arch = "x86_64"))]
    false
}

pub fn is_installed() -> bool {
    installed_exe().is_some_and(|p| p.exists())
}

/// Dal pannello: rilancia questo eseguibile come amministratore (richiesta UAC) e aspetta.
pub fn set_installed(on: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (verb, file) = (wide("runas"), wide(&exe));
    let args = wide(if on { INSTALL_FLAG } else { REMOVE_FLAG });
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = args.as_ptr();
        if ShellExecuteExW(&mut info) == 0 {
            let e = io::Error::last_os_error();
            return Err(if e.raw_os_error() == Some(ERROR_CANCELLED as i32) { "operazione annullata".into() } else { e.to_string() });
        }
        if info.hProcess.is_null() {
            return Err("processo di installazione non avviato".into());
        }
        let process = OwnedHandle::from_raw_handle(info.hProcess);
        WaitForSingleObject(process.as_raw_handle(), INFINITE);
        let mut code = 1;
        GetExitCodeProcess(process.as_raw_handle(), &mut code);
        if code == 0 { Ok(()) } else { Err(message(code)) }
    }
}

/// `--installa-sensore` (come amministratore).
pub fn install() -> ExitCode {
    match try_install() {
        Ok(()) => ExitCode::SUCCESS,
        Err(NEEDS_REBOOT) => ExitCode::from(NEEDS_REBOOT),
        Err(code) => {
            // Niente installazioni a metà: il pannello mostrerebbe l'opzione come attiva.
            try_remove().ok();
            ExitCode::from(code)
        }
    }
}

/// `--rimuovi-sensore` (come amministratore). PawnIO resta: può servire ad altri programmi.
pub fn remove() -> ExitCode {
    try_remove().map_or_else(ExitCode::from, |()| ExitCode::SUCCESS)
}

fn try_install() -> Result<(), u8> {
    let exe = installed_exe().ok_or(FAILED_FILES)?;
    let dir = exe.parent().ok_or(FAILED_FILES)?;
    fs::create_dir_all(dir).map_err(|_| FAILED_FILES)?;
    // Se c'è già una versione precedente è in esecuzione e l'exe è bloccato.
    schtasks(&["/End".as_ref(), "/TN".as_ref(), TASK.as_ref()]);
    let source = std::env::current_exe().map_err(|_| FAILED_FILES)?;
    retry(|| fs::copy(&source, &exe).map(drop)).map_err(|_| FAILED_FILES)?;

    let reboot = pawnio_version().is_none_or(|v| v < PAWNIO_VERSION) && install_pawnio(dir)?;

    let user = current_user().ok_or(FAILED_TASK)?;
    let xml = dir.join("attivita.xml");
    let bytes: Vec<u8> = [0xFEFF].into_iter().chain(task_xml(&user, &exe).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    fs::write(&xml, bytes).map_err(|_| FAILED_TASK)?;
    let created = schtasks(&["/Create".as_ref(), "/F".as_ref(), "/TN".as_ref(), TASK.as_ref(), "/XML".as_ref(), xml.as_ref()]);
    fs::remove_file(&xml).ok();
    if !created || !schtasks(&["/Run".as_ref(), "/TN".as_ref(), TASK.as_ref()]) {
        return Err(FAILED_TASK);
    }
    if reboot { Err(NEEDS_REBOOT) } else { Ok(()) }
}

fn try_remove() -> Result<(), u8> {
    let exe = installed_exe().ok_or(FAILED_FILES)?;
    schtasks(&["/End".as_ref(), "/TN".as_ref(), TASK.as_ref()]);
    schtasks(&["/Delete".as_ref(), "/F".as_ref(), "/TN".as_ref(), TASK.as_ref()]);
    retry(|| match fs::remove_file(&exe) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    })
    .map_err(|_| FAILED_FILES)?;
    // Riesce solo se la cartella è vuota.
    exe.parent().map(fs::remove_dir);
    Ok(())
}

/// Installer ufficiale incluso nell'exe, estratto nella cartella protetta. `true` se serve
/// riavviare il PC.
fn install_pawnio(dir: &Path) -> Result<bool, u8> {
    let setup = dir.join("PawnIO_setup.exe");
    fs::write(&setup, PAWNIO_SETUP).map_err(|_| FAILED_FILES)?;
    let status = Command::new(&setup).args(["-install", "-silent"]).status();
    retry(|| fs::remove_file(&setup)).ok();
    match status.ok().and_then(|s| s.code()) {
        Some(0) => Ok(false),
        Some(3010) => Ok(true),
        _ => Err(FAILED_PAWNIO),
    }
}

fn pawnio_version() -> Option<[u32; 3]> {
    let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO");
    let name = wide("DisplayVersion");
    [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY].into_iter().find_map(|view| {
        let mut buf = [0u16; 64];
        let mut bytes = size_of_val(&buf) as u32;
        let err = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ | view,
                null_mut(),
                buf.as_mut_ptr() as *mut c_void,
                &mut bytes,
            )
        };
        (err == ERROR_SUCCESS).then(|| parse_version(&from_wide(&buf).to_string_lossy()))
    })
}

fn parse_version(s: &str) -> [u32; 3] {
    let mut parts = s.split('.').map(|p| p.parse().unwrap_or(0));
    std::array::from_fn(|_| parts.next().unwrap_or(0))
}

/// Attività all'accesso dell'utente, con privilegi elevati, senza limiti di durata o batteria.
fn task_xml(user: &str, exe: &Path) -> String {
    let user = escape(user);
    let exe = escape(&exe.display().to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Legge la temperatura della CPU per USB Screen. Si attiva e disattiva dal pannello.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger><UserId>{user}</UserId></LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec><Command>"{exe}"</Command><Arguments>{RUN_FLAG}</Arguments></Exec>
  </Actions>
</Task>
"#
    )
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn schtasks(args: &[&OsStr]) -> bool {
    let Some(exe) = system_dir().map(|d| d.join("schtasks.exe")) else { return false };
    Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).status().is_ok_and(|s| s.success())
}

/// Un processo appena fermato tiene bloccato il suo exe ancora per qualche istante.
fn retry(mut f: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match f() {
            Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(200)),
            r => return r,
        }
    }
}

fn installed_exe() -> Option<PathBuf> {
    unsafe {
        let mut path = null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, null_mut(), &mut path);
        let dir = (hr >= 0).then(|| {
            let len = (0..).take_while(|&i| *path.add(i) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path, len)))
        });
        CoTaskMemFree(path as *const c_void);
        dir.map(|d| d.join(r"USB Screen\usb-screen.exe"))
    }
}

fn system_dir() -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (n > 0 && n < buf.len()).then(|| from_wide(&buf).into())
}

/// `DOMINIO\utente` del processo.
fn current_user() -> Option<String> {
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    unsafe { GetUserNameExW(NameSamCompatible, buf.as_mut_ptr(), &mut len) }.then(|| from_wide(&buf).to_string_lossy().into_owned())
}

fn from_wide(buf: &[u16]) -> OsString {
    OsString::from_wide(buf.split(|&c| c == 0).next().unwrap_or_default())
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioni() {
        assert_eq!(parse_version("2.2.0.0"), PAWNIO_VERSION);
        assert!(parse_version("2.1.0") < PAWNIO_VERSION);
        assert!(parse_version("2.10") > PAWNIO_VERSION);
    }

    #[test]
    fn nomi_nel_file_xml() {
        let xml = task_xml(r"PC\Rossi & C", Path::new(r"C:\Program Files\USB Screen\usb-screen.exe"));
        assert!(xml.contains(r"<UserId>PC\Rossi &amp; C</UserId>"));
        assert!(xml.contains(r#"<Command>"C:\Program Files\USB Screen\usb-screen.exe"</Command>"#));
    }
}
