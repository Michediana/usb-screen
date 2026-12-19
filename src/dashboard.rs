//! Dashboard dei parametri di sistema per il Turing Smart Screen 3,5".
//!
//! Uso: usb-screen --dashboard [PORTA] [LUMINOSITÀ%] [hz=1..5] [tema=NOME] [layout=FILE] [v] [inv]
//!      usb-screen stop    (ferma in modo pulito l'istanza in esecuzione)
//! Prima dello standby del PC sullo schermo compare un avviso (vedi `standby.rs`).
//! Senza porta, lo schermo viene cercato automaticamente (VID 1A86, PID 5722).
//! Predefinito orizzontale (480×320); "v" passa in verticale, "inv" ruota di 180°.
//! Con layout=FILE i widget seguono quel file (vedi `layout.rs`), ricaricato quando cambia.
//! Impostazioni e avvio con Windows si gestiscono dal pannello (`usb-screen` senza argomenti).

use crate::tray::{self, Tray};
use chrono::{Local, Timelike};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};
use usb_screen::draw::{self, History};
use usb_screen::frame::Frame;
use usb_screen::layout::{Layout, Widget};
use usb_screen::screen::{Orientation, Screen};
use usb_screen::shutdown::{self, Shutdown};
use usb_screen::standby::{Standby, Wake};
use usb_screen::stats::Stats;
use usb_screen::theme::{self, Theme};

const REPORT_SECS: u64 = 60;
/// Oltre i 5 Hz il carico CPU letto da sysinfo non è più affidabile (serve ≥ 200 ms tra due letture).
const MAX_HZ: u32 = 5;

/// `usb-screen stop`: chiede l'arresto dell'istanza in esecuzione.
pub fn stop() {
    if shutdown::request_stop() {
        println!("Arresto richiesto: la dashboard si ferma dopo il fotogramma in corso.");
    } else {
        println!("Nessuna dashboard in esecuzione.");
    }
}

/// Avvia la dashboard con gli argomenti dati (senza `--dashboard`).
pub fn main(args: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    let Some(stop) = Shutdown::install() else {
        eprintln!("La dashboard è già in esecuzione (per fermarla: usb-screen stop).");
        return Ok(());
    };
    let standby = Standby::install();
    if standby.is_none() {
        eprintln!("Avviso di standby non disponibile.");
    }
    let tray = Tray::install();
    if tray.is_none() {
        eprintln!("Icona nell'area di notifica non disponibile.");
    }
    let restart_args = args.clone();

    // Argomenti in qualsiasi ordine: un numero è la luminosità, "hz=N" la frequenza di
    // aggiornamento, "tema=NOME" i colori, "v" e "inv" l'orientamento, il resto è la porta.
    let (mut port_arg, mut brightness, mut portrait, mut flipped) = (None, 40u8, false, false);
    let mut hz = MAX_HZ;
    let mut theme = &theme::ALL[0];
    let mut layout_path = None;
    for arg in args {
        if let Ok(b) = arg.parse() {
            brightness = b;
        } else if let Some(n) = arg.to_lowercase().strip_prefix("hz=").and_then(|n| n.parse().ok()) {
            hz = u32::clamp(n, 1, MAX_HZ);
        } else if let Some(key) = arg.to_lowercase().strip_prefix("tema=") {
            match theme::find(key) {
                Some(t) => theme = t,
                None => eprintln!("Tema \"{key}\" sconosciuto, uso quello predefinito."),
            }
        } else if arg.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("layout=")) {
            layout_path = Some(PathBuf::from(&arg[7..]));
        } else if arg.eq_ignore_ascii_case("inv") {
            flipped = true;
        } else if arg.eq_ignore_ascii_case("v") {
            portrait = true;
        } else {
            port_arg = Some(arg);
        }
    }
    let orientation = match (portrait, flipped) {
        (false, false) => Orientation::Landscape,
        (false, true) => Orientation::ReverseLandscape,
        (true, false) => Orientation::Portrait,
        (true, true) => Orientation::ReversePortrait,
    };

    let mut stats = Stats::new();
    let mut history = History::default();
    let mut layout = LayoutFile::new(layout_path, matches!(orientation, Orientation::Portrait | Orientation::ReversePortrait));
    let retry = Duration::from_secs(3);
    loop {
        let port = match port_arg.clone().or_else(Screen::find_port) {
            Some(p) => p,
            None => {
                eprintln!("Schermo non trovato, riprovo...");
                if stop.wait(retry) {
                    break;
                }
                continue;
            }
        };
        let mut d = Dashboard { stats: &mut stats, history: &mut history, layout: &mut layout, theme };
        match run(&port, brightness, orientation, hz, &mut d, &stop, standby.as_ref()) {
            Ok(Exit::Stopped) => break,
            // Dopo lo standby la porta USB può essere stata reimpostata: si riparte da capo.
            Ok(Exit::Resumed) => println!("Ripresa dallo standby, riconnessione..."),
            Err(e) => {
                eprintln!("Errore su {port}: {e}. Riconnessione tra 3 secondi...");
                if stop.wait(retry) {
                    break;
                }
            }
        }
    }
    if let Some(tray) = tray {
        tray.remove();
    }
    if tray::restart_requested() {
        // L'evento con nome va chiuso prima, altrimenti la nuova istanza crede che
        // questa sia ancora in esecuzione ed esce subito. Output e registro restano gli stessi.
        drop(stop);
        println!("Riavvio della dashboard...");
        Command::new(std::env::current_exe()?).arg(crate::DASHBOARD_FLAG).args(restart_args).spawn()?;
        return Ok(());
    }
    println!("Dashboard fermata.");
    Ok(())
}

/// Disposizione corrente, ricaricata dal file quando cambia la data di modifica:
/// così l'editor del pannello aggiorna lo schermo senza riavviare la dashboard.
struct LayoutFile {
    path: Option<PathBuf>,
    portrait: bool,
    modified: Option<SystemTime>,
    widgets: Vec<Widget>,
}

impl LayoutFile {
    fn new(path: Option<PathBuf>, portrait: bool) -> Self {
        let widgets = Layout::default().widgets(portrait).clone();
        let mut file = Self { path, portrait, modified: None, widgets };
        file.reload_if_changed();
        file
    }

    fn reload_if_changed(&mut self) {
        let Some(path) = &self.path else { return };
        let modified = modified(path);
        if modified != self.modified {
            self.modified = modified;
            self.widgets = Layout::load(path).widgets(self.portrait).clone();
            println!("Layout caricato da {} ({} widget).", path.display(), self.widgets.len());
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Stato che sopravvive alle riconnessioni.
struct Dashboard<'a> {
    stats: &'a mut Stats,
    history: &'a mut History,
    layout: &'a mut LayoutFile,
    theme: &'static Theme,
}

enum Exit {
    Stopped,
    Resumed,
}

/// Disegna finché non viene chiesto l'arresto o il PC non torna dallo standby.
fn run(
    port: &str,
    brightness: u8,
    orientation: Orientation,
    hz: u32,
    d: &mut Dashboard,
    stop: &Shutdown,
    standby: Option<&Standby>,
) -> Result<Exit, Box<dyn std::error::Error>> {
    println!("Apro {port} ({hz} Hz)...");
    let mut screen = Screen::open(port)?;
    screen.screen_on()?;
    screen.set_orientation(orientation)?;
    screen.set_brightness(brightness)?;
    sleep(Duration::from_millis(100));

    // Un fotogramma vuoto nuovo forza l'invio completo dopo ogni (ri)connessione.
    let mut frame = Frame::new(orientation.size());
    let period_ms = 1000 / hz;
    // Statistiche di invio, stampate ogni REPORT_SECS secondi.
    let (mut send_total, mut send_max, mut px_total, mut frames) = (Duration::ZERO, Duration::ZERO, 0usize, 0u32);
    let mut last_report = Instant::now();
    let mut last_stripe = Instant::now();
    let mut last_second = None;
    loop {
        if last_report.elapsed().as_secs() >= REPORT_SECS {
            let avg = send_total / frames.max(1);
            let kb = px_total * 2 / frames.max(1) as usize / 1024;
            let fps = frames as f32 / last_report.elapsed().as_secs_f32();
            println!("Ultimi {REPORT_SECS} s: {fps:.1} fotogrammi/s, invio medio {avg:.0?} (max {send_max:.0?}), {kb} KB per fotogramma");
            (send_total, send_max, px_total, frames) = (Duration::ZERO, Duration::ZERO, 0, 0);
            last_report = Instant::now();
        }
        // Una fascia al secondo rimandata per intero, così un eventuale errore di
        // trasmissione non resta a schermo più di ~20 s.
        if last_stripe.elapsed().as_secs() >= 1 {
            frame.refresh_next_stripe();
            last_stripe = Instant::now();
            d.layout.reload_if_changed();
        }
        let snap = d.stats.sample();
        // Un campione al secondo per i grafici, qualunque sia la frequenza.
        let second = Local::now().second();
        if last_second != Some(second) {
            d.history.push(&snap);
            last_second = Some(second);
        }
        draw::render(&mut frame, d.theme, &d.layout.widgets, &snap, d.history);
        let started = Instant::now();
        px_total += frame.flush(&mut screen)?;
        let took = started.elapsed();
        send_total += took;
        send_max = send_max.max(took);
        frames += 1;
        // Aspetta il prossimo multiplo del periodo, così l'orologio scatta sul secondo esatto.
        // L'attesa è anche l'unico punto in cui si esce: mai a metà di un invio.
        let sub = Local::now().timestamp_subsec_millis().min(999);
        let ms = ((sub / period_ms + 1) * period_ms).min(1000) - sub;
        let timeout = Duration::from_millis(ms as u64);
        let wake = match standby {
            Some(s) => s.wait(stop, timeout),
            None if stop.wait(timeout) => Wake::Stop,
            None => Wake::Timeout,
        };
        match (wake, standby) {
            (Wake::Timeout, _) => {}
            (Wake::Suspend, Some(s)) => {
                println!("PC in standby.");
                draw::render_standby(&mut frame, d.theme);
                // Anche se l'invio fallisce bisogna lasciar proseguire la sospensione.
                let sent = frame.flush(&mut screen);
                if s.sleep_until_resumed(stop) {
                    return Ok(Exit::Resumed);
                }
                sent?;
                draw::render_stopped(&mut frame, d.theme);
                frame.flush(&mut screen)?;
                return Ok(Exit::Stopped);
            }
            _ => {
                draw::render_stopped(&mut frame, d.theme);
                frame.flush(&mut screen)?;
                return Ok(Exit::Stopped);
            }
        }
    }
}
