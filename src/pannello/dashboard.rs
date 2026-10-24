//! Avvio e arresto di `usb-screen.exe`, che sta nella stessa cartella del pannello.
//! Gira senza finestra; il suo output finisce nel registro `dashboard.log`.

use crate::settings::{self, Settings};
use usb_screen::shutdown;
use std::fs::{self, File};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn is_running() -> bool {
    shutdown::is_running()
}

pub fn start(s: &Settings) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("usb-screen.exe");
    if !exe.exists() {
        return Err(format!("{} non trovato", exe.display()));
    }
    fs::create_dir_all(settings::dir()).map_err(|e| e.to_string())?;
    // Il registro riparte da zero a ogni avvio, così non cresce all'infinito.
    let log = File::create(settings::log_path()).map_err(|e| e.to_string())?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    Command::new(exe)
        .args(s.args())
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Chiede l'arresto pulito (dopo il fotogramma in corso) e aspetta che il processo esca.
pub fn stop() -> Result<(), String> {
    if !shutdown::request_stop() {
        return Ok(());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while is_running() {
        if Instant::now() > deadline {
            return Err("la dashboard non si è fermata entro 10 secondi".into());
        }
        sleep(Duration::from_millis(100));
    }
    Ok(())
}

pub fn restart(s: &Settings) -> Result<(), String> {
    stop()?;
    start(s)
}
