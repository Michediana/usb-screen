//! Dashboard dei parametri di sistema per il Turing Smart Screen 3,5".
//!
//! Uso: cargo run --release -- [PORTA] [LUMINOSITÀ%] [hz=1..5] [tema=NOME] [v] [inv]
//!      cargo run --release -- stop    (ferma in modo pulito l'istanza in esecuzione)
//! Senza porta, lo schermo viene cercato automaticamente (VID 1A86, PID 5722).
//! Predefinito orizzontale (480×320); "v" passa in verticale, "inv" ruota di 180°.
//! Impostazioni e avvio con Windows si gestiscono dal pannello: usb-screen-pannello.

mod cpufreq;
mod frame;
mod screen;
mod shutdown;
mod stats;
mod theme;

use chrono::{Datelike, Local, Timelike};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, PrimitiveStyleBuilder, Rectangle, RoundedRectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use frame::Frame;
use profont::{PROFONT_12_POINT, PROFONT_18_POINT, PROFONT_24_POINT};
use screen::{Orientation, Screen};
use shutdown::Shutdown;
use stats::{Snapshot, Stats};
use theme::{BarStyle, CardStyle, Theme};
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Tema scelto all'avvio, fisso per tutta l'esecuzione.
static THEME: OnceLock<&'static Theme> = OnceLock::new();

fn th() -> &'static Theme {
    THEME.get().copied().unwrap_or(&theme::ALL[0])
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const REPORT_SECS: u64 = 60;
/// Oltre i 5 Hz il carico CPU letto da sysinfo non è più affidabile (serve ≥ 200 ms tra due letture).
const MAX_HZ: u32 = 5;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).is_some_and(|a| a.eq_ignore_ascii_case("stop")) {
        if shutdown::request_stop() {
            println!("Arresto richiesto: la dashboard si ferma dopo il fotogramma in corso.");
        } else {
            println!("Nessuna dashboard in esecuzione.");
        }
        return Ok(());
    }
    let Some(stop) = Shutdown::install() else {
        eprintln!("La dashboard è già in esecuzione (per fermarla: usb-screen stop).");
        return Ok(());
    };

    // Argomenti in qualsiasi ordine: un numero è la luminosità, "hz=N" la frequenza di
    // aggiornamento, "tema=NOME" i colori, "v" e "inv" l'orientamento, il resto è la porta.
    let (mut port_arg, mut brightness, mut portrait, mut flipped) = (None, 40u8, false, false);
    let mut hz = MAX_HZ;
    for arg in std::env::args().skip(1) {
        if let Ok(b) = arg.parse() {
            brightness = b;
        } else if let Some(n) = arg.to_lowercase().strip_prefix("hz=").and_then(|n| n.parse().ok()) {
            hz = u32::clamp(n, 1, MAX_HZ);
        } else if let Some(key) = arg.to_lowercase().strip_prefix("tema=") {
            match theme::find(key) {
                Some(t) => _ = THEME.set(t),
                None => eprintln!("Tema \"{key}\" sconosciuto, uso quello predefinito."),
            }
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
        match run(&port, brightness, orientation, hz, &mut stats, &stop) {
            Ok(()) => break,
            Err(e) => {
                eprintln!("Errore su {port}: {e}. Riconnessione tra 3 secondi...");
                if stop.wait(retry) {
                    break;
                }
            }
        }
    }
    println!("Dashboard fermata.");
    Ok(())
}

/// Disegna finché non viene chiesto l'arresto (allora restituisce `Ok`).
fn run(
    port: &str,
    brightness: u8,
    orientation: Orientation,
    hz: u32,
    stats: &mut Stats,
    stop: &Shutdown,
) -> Result<(), Box<dyn std::error::Error>> {
    println!("Apro {port} ({hz} Hz)...");
    let mut screen = Screen::open(port)?;
    screen.screen_on()?;
    screen.set_orientation(orientation)?;
    screen.set_brightness(brightness)?;
    sleep(Duration::from_millis(100));

    // Un fotogramma vuoto nuovo forza l'invio completo dopo ogni (ri)connessione.
    let mut frame = Frame::new(orientation.size());
    let landscape = matches!(orientation, Orientation::Landscape | Orientation::ReverseLandscape);
    let period_ms = 1000 / hz;
    // Statistiche di invio, stampate ogni REPORT_SECS secondi.
    let (mut send_total, mut send_max, mut px_total, mut frames) = (Duration::ZERO, Duration::ZERO, 0usize, 0u32);
    let mut last_report = Instant::now();
    let mut last_stripe = Instant::now();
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
        }
        let snap = stats.sample();
        frame.clear(th().bg).ok();
        if landscape {
            draw_landscape(&mut frame, &snap);
        } else {
            draw_portrait(&mut frame, &snap);
        }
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
        if stop.wait(Duration::from_millis(ms as u64)) {
            draw_stopped(&mut frame);
            frame.flush(&mut screen)?;
            return Ok(());
        }
    }
}

/// Ultimo fotogramma, per non lasciare a schermo valori fermi che sembrano veri.
fn draw_stopped(fb: &mut Frame) {
    fb.clear(th().bg).ok();
    let size = fb.size();
    let (cx, cy) = (size.width as i32 / 2, size.height as i32 / 2);
    text(fb, "Dashboard ferma", cx, cy - 15, &PROFONT_18_POINT, th().dim, Alignment::Center);
}

/// 480×320: CPU, RAM e rete a sinistra; GPU e dischi a destra.
fn draw_landscape(fb: &mut Frame, s: &Snapshot) {
    header(fb, 4);
    cpu(fb, Panel::new(6, 38, 232, 120), s);
    ram(fb, Panel::new(6, 164, 232, 86), s);
    net(fb, Panel::new(6, 256, 232, 58), s);
    gpu(fb, Panel::new(242, 38, 232, 120), s);
    let p = Panel::new(242, 164, 232, 150);
    card(fb, p, "DISCHI", "", th().net, "");
    disks(fb, p, p.y + 40, 4, s);
}

/// 320×480: tutto in colonna, i dischi sotto la rete.
fn draw_portrait(fb: &mut Frame, s: &Snapshot) {
    header(fb, 4);
    cpu(fb, Panel::new(6, 38, 308, 118), s);
    gpu(fb, Panel::new(6, 162, 308, 118), s);
    ram(fb, Panel::new(6, 286, 308, 80), s);
    let p = Panel::new(6, 372, 308, 106);
    net(fb, p, s);
    disks(fb, p, p.y + 56, 2, s);
}

/// Posizione di un riquadro della dashboard; `left`/`right` sono i margini interni del testo.
#[derive(Clone, Copy)]
struct Panel {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

impl Panel {
    fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }
    fn left(&self) -> i32 {
        self.x + 10
    }
    fn right(&self) -> i32 {
        self.x + self.w as i32 - 10
    }
}

fn header(fb: &mut Frame, y: i32) {
    let w = fb.size().width as i32;
    let now = Local::now();
    let day = ["lun", "mar", "mer", "gio", "ven", "sab", "dom"][now.weekday().num_days_from_monday() as usize];
    text(fb, &format!("{:02}:{:02}:{:02}", now.hour(), now.minute(), now.second()), 10, y, &PROFONT_24_POINT, th().clock, Alignment::Left);
    text(fb, &format!("{day} {:02}/{:02}", now.day(), now.month()), w - 10, y + 8, &PROFONT_12_POINT, th().dim, Alignment::Right);
}

fn cpu(fb: &mut Frame, p: Panel, s: &Snapshot) {
    card(fb, p, "CPU", &s.cpu_name, th().cpu, &format!("{:.0}%", s.cpu_usage));
    bar(fb, p, p.y + 40, 14, s.cpu_usage / 100.0, th().cpu);
    core_bars(fb, p, p.y + 62, 24, &s.cpu_cores);
    text(fb, &format!("{:.2} GHz", s.cpu_ghz), p.left(), p.y + 94, &PROFONT_12_POINT, th().dim, Alignment::Left);
    let busiest = s.cpu_cores.iter().copied().reduce(f32::max).unwrap_or(0.0);
    text(fb, &format!("max core {busiest:.0}%"), p.right(), p.y + 94, &PROFONT_12_POINT, th().dim, Alignment::Right);
}

/// Una mini-barra verticale per core logico, riempita dal basso.
fn core_bars(fb: &mut Frame, p: Panel, y: i32, h: u32, cores: &[f32]) {
    if cores.is_empty() {
        return;
    }
    const GAP: i32 = 2;
    let n = cores.len() as i32;
    let full = p.right() - p.left();
    let bw = ((full - GAP * (n - 1)) / n).max(1);
    // Centra il gruppo: la divisione intera può lasciare qualche pixel libero.
    let x0 = p.left() + (full - (bw * n + GAP * (n - 1))) / 2;
    for (i, &load) in cores.iter().enumerate() {
        let x = x0 + i as i32 * (bw + GAP);
        meter(fb, Rectangle::new(Point::new(x, y), Size::new(bw as u32, h)), load / 100.0, th().cpu, true);
    }
}

fn gpu(fb: &mut Frame, p: Panel, s: &Snapshot) {
    let Some(g) = &s.gpu else {
        card(fb, p, "GPU", "", th().gpu, "");
        text(fb, "NVML non disponibile", p.left(), p.y + 50, &PROFONT_12_POINT, th().dim, Alignment::Left);
        return;
    };
    let name = g.name.trim_start_matches("NVIDIA ").trim_start_matches("GeForce ");
    card(fb, p, "GPU", name, th().gpu, &format!("{:.0}%", g.usage));
    bar(fb, p, p.y + 40, 14, g.usage / 100.0, th().gpu);
    let temp_color = if g.temp >= 80 { th().hot } else { th().dim };
    text(fb, &format!("{} C", g.temp), p.left(), p.y + 62, &PROFONT_12_POINT, temp_color, Alignment::Left);
    text(fb, &format!("{:.0} W", g.power_w), p.right(), p.y + 62, &PROFONT_12_POINT, th().dim, Alignment::Right);
    let (used, total) = (g.mem_used as f64 / GIB, g.mem_total as f64 / GIB);
    text(fb, &format!("VRAM {used:.1} / {total:.1} GB"), p.left(), p.y + 84, &PROFONT_12_POINT, th().dim, Alignment::Left);
    bar(fb, p, p.y + 106, 5, (used / total) as f32, th().gpu);
}

fn ram(fb: &mut Frame, p: Panel, s: &Snapshot) {
    let frac = s.ram_used as f32 / s.ram_total.max(1) as f32;
    card(fb, p, "RAM", "", th().ram,&format!("{:.0}%", frac * 100.0));
    bar(fb, p, p.y + 40, 14, frac, th().ram);
    let (used, total) = (s.ram_used as f64 / GIB, s.ram_total as f64 / GIB);
    text(fb, &format!("{used:.1} / {total:.1} GB"), p.left(), p.y + 62, &PROFONT_12_POINT, th().dim, Alignment::Left);
}

fn net(fb: &mut Frame, p: Panel, s: &Snapshot) {
    card(fb, p, "RETE", "", th().net, "");
    text(fb, &format!("v {}", rate(s.net_down)), p.left(), p.y + 36, &PROFONT_12_POINT, th().text, Alignment::Left);
    text(fb, &format!("^ {}", rate(s.net_up)), p.right(), p.y + 36, &PROFONT_12_POINT, th().text, Alignment::Right);
}

/// Una riga per disco (nome, usato / totale) con barra sottile, a partire da `y`.
fn disks(fb: &mut Frame, p: Panel, y: i32, max: usize, s: &Snapshot) {
    for (i, (mount, used, total)) in s.disks.iter().take(max).enumerate() {
        let dy = y + i as i32 * 26;
        let (u, t) = (*used as f64 / GIB, *total as f64 / GIB);
        text(fb, mount.trim_end_matches('\\'), p.left(), dy, &PROFONT_12_POINT, th().dim, Alignment::Left);
        text(fb, &format!("{u:.0} / {t:.0} GB"), p.right(), dy, &PROFONT_12_POINT, th().dim, Alignment::Right);
        bar(fb, p, dy + 17, 5, (u / t) as f32, th().net);
    }
}

/// Riquadro con titolo colorato a sinistra, eventuale sottotitolo piccolo accanto
/// (es. il modello) e valore grande a destra.
fn card(fb: &mut Frame, p: Panel, title: &str, subtitle: &str, accent: Rgb565, value: &str) {
    let t = th();
    let shape = RoundedRectangle::with_equal_corners(Rectangle::new(Point::new(p.x, p.y), Size::new(p.w, p.h)), Size::new(t.radius, t.radius));
    match t.card_style {
        CardStyle::Filled => {
            shape.into_styled(PrimitiveStyle::with_fill(t.card)).draw(fb).ok();
            Rectangle::new(Point::new(p.x, p.y + 8), Size::new(3, p.h - 16)).into_styled(PrimitiveStyle::with_fill(accent)).draw(fb).ok();
        }
        CardStyle::Outline => {
            let style = PrimitiveStyleBuilder::new().fill_color(t.card).stroke_color(accent).stroke_width(1).build();
            shape.into_styled(style).draw(fb).ok();
        }
    }
    text(fb, title, p.left(), p.y + 8, &PROFONT_18_POINT, accent, Alignment::Left);
    text(fb, value, p.right(), p.y + 4, &PROFONT_24_POINT, th().text, Alignment::Right);
    if !subtitle.is_empty() {
        // Spazio tra il titolo e il valore più largo possibile ("100%"), così il
        // sottotitolo non cambia lunghezza quando cambia il valore.
        let x = p.left() + width(title, &PROFONT_18_POINT) + 8;
        let end = p.right() - width("100%", &PROFONT_24_POINT) - 6;
        let max_chars = ((end - x) / width("x", &PROFONT_12_POINT)).max(0) as usize;
        let fitted: String = subtitle.chars().take(max_chars).collect();
        text(fb, fitted.trim_end(), x, p.y + 14, &PROFONT_12_POINT, th().dim, Alignment::Left);
    }
}

fn width(s: &str, font: &MonoFont<'static>) -> i32 {
    let n = s.chars().count() as i32;
    n * font.character_size.width as i32 + (n - 1).max(0) * font.character_spacing as i32
}

/// Barra orizzontale a tutta larghezza del riquadro.
fn bar(fb: &mut Frame, p: Panel, y: i32, h: u32, frac: f32, color: Rgb565) {
    let full = (p.right() - p.left()) as u32;
    meter(fb, Rectangle::new(Point::new(p.left(), y), Size::new(full, h)), frac, color, false);
}

/// Indicatore nello stile del tema, riempito da sinistra (o dal basso se `vertical`);
/// diventa del colore di allarme oltre il 90%.
fn meter(fb: &mut Frame, r: Rectangle, frac: f32, color: Rgb565, vertical: bool) {
    let t = th();
    let frac = if frac.is_finite() { frac.clamp(0.0, 1.0) } else { 0.0 };
    let hot = frac >= 0.9;
    let color = if hot { t.hot } else { color };
    let len = if vertical { r.size.height } else { r.size.width };
    let filled = (len as f32 * frac).round() as u32;
    // Tratto [a, b) misurato dall'inizio della barra.
    let span = |a: u32, b: u32| {
        if vertical {
            Rectangle::new(r.top_left + Point::new(0, (len - b) as i32), Size::new(r.size.width, b - a))
        } else {
            Rectangle::new(r.top_left + Point::new(a as i32, 0), Size::new(b - a, r.size.height))
        }
    };
    let fill = |fb: &mut Frame, rect: Rectangle, c: Rgb565| {
        rect.into_styled(PrimitiveStyle::with_fill(c)).draw(fb).ok();
    };
    match t.bar_style {
        BarStyle::Solid => {
            fill(fb, r, t.track);
            if filled > 0 {
                fill(fb, span(0, filled), color);
            }
        }
        BarStyle::Segmented => {
            // Gli spazi tra i blocchi lasciano vedere il riquadro sotto.
            let (seg, gap) = if vertical { (2, 1) } else { (6, 2) };
            for a in (0..len).step_by((seg + gap) as usize) {
                let b = (a + seg).min(len);
                let lit = a + (b - a) / 2 < filled;
                fill(fb, span(a, b), if lit { color } else { t.track });
            }
        }
        BarStyle::Gradient(end) => {
            fill(fb, r, t.track);
            // Il colore dipende dalla posizione lungo tutta la barra, non dal valore:
            // salendo si scopre la sfumatura invece di comprimerla.
            if hot {
                fill(fb, span(0, filled), color);
                return;
            }
            for i in 0..filled {
                fill(fb, span(i, i + 1), lerp(color, end, i as f32 / (len - 1).max(1) as f32));
            }
        }
    }
}

fn lerp(a: Rgb565, b: Rgb565, k: f32) -> Rgb565 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Rgb565::new(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

fn text(fb: &mut Frame, s: &str, x: i32, y: i32, font: &MonoFont<'static>, color: Rgb565, align: Alignment) {
    let style = TextStyleBuilder::new().alignment(align).baseline(Baseline::Top).build();
    Text::with_text_style(s, Point::new(x, y), MonoTextStyle::new(font, color), style).draw(fb).ok();
}

fn rate(bytes_per_sec: f64) -> String {
    match bytes_per_sec {
        b if b >= 1024.0 * 1024.0 => format!("{:.1} MB/s", b / 1024.0 / 1024.0),
        b => format!("{:.0} KB/s", b / 1024.0),
    }
}

