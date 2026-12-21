//! usb-screen: pannello di controllo e dashboard in un solo eseguibile.
//!
//! Uso: usb-screen                          (apre il pannello)
//!      usb-screen --avvio                  (avvia la dashboard con le impostazioni salvate ed esce;
//!                                           è il comando registrato per l'avvio con Windows)
//!      usb-screen --dashboard [ARGOMENTI]  (dashboard, vedi `src/dashboard.rs`)
//!      usb-screen stop                     (ferma la dashboard in esecuzione)
//!      usb-screen --sensore                (temperatura della CPU, vedi `src/sensore.rs`; lo avvia
//!                                           un'attività pianificata, come amministratore)
//!      usb-screen --installa-sensore | --rimuovi-sensore  (lanciati dal pannello, con UAC)
//! Per compatibilità, qualsiasi altro argomento avvia la dashboard come `--dashboard`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dashboard;
mod icon;
mod pannello;
mod sensore;
mod tray;

use std::process::ExitCode;
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};

pub const DASHBOARD_FLAG: &str = "--dashboard";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return match pannello::main() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    attach_parent_console();
    match args[0].as_str() {
        sensore::RUN_FLAG => return sensore::run(),
        sensore::INSTALL_FLAG => return sensore::install(),
        sensore::REMOVE_FLAG => return sensore::remove(),
        _ => {}
    }
    if args[0] == pannello::AUTOSTART_FLAG {
        pannello::autostart();
        return ExitCode::SUCCESS;
    }
    if args[0].eq_ignore_ascii_case("stop") {
        dashboard::stop();
        return ExitCode::SUCCESS;
    }
    if args[0] == DASHBOARD_FLAG {
        args.remove(0);
    }
    match dashboard::main(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// In release l'eseguibile è un'applicazione a finestra e non ha una console propria: se è
/// stato lanciato da un terminale, si aggancia a quello per mostrare i messaggi. Se l'output
/// è già rediretto (per esempio sul registro, quando lo avvia il pannello) non fa nulla.
fn attach_parent_console() {
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
