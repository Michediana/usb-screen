//! Disegno della dashboard: i widget del layout, nello stile del tema.
//! Lo usano sia la dashboard (sul fotogramma da inviare allo schermo) sia l'anteprima
//! dell'editor nel pannello, così quello che si vede nel pannello è identico allo schermo.

use crate::layout::{Kind, Widget};
use crate::stats::Snapshot;
use crate::theme::{BarStyle, CardStyle, Theme};
use chrono::{Datelike, Local, Timelike};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, PrimitiveStyleBuilder, Rectangle, RoundedRectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use profont::{PROFONT_12_POINT, PROFONT_18_POINT, PROFONT_24_POINT};
use std::collections::VecDeque;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
/// Altezza di una riga in `PROFONT_12_POINT`.
const LINE: i32 = 15;
/// Campioni tenuti per i grafici (uno al secondo): bastano per il riquadro più largo.
const HISTORY: usize = 480;

/// Temperatura della CPU (°C) da cui il valore diventa rosso.
const HOT_CPU: f32 = 85.0;
/// Estremi del tachimetro della temperatura, in °C.
const GAUGE_MIN: f32 = 20.0;
const GAUGE_MAX: f32 = 100.0;
/// Altezza dell'arco di 270° rispetto al diametro.
const GAUGE_HEIGHT: f32 = 0.854;
/// Tacche nei temi a blocchetti: una ogni 5 °C.
const GAUGE_TICKS: f32 = 16.0;

/// Storico dei valori per i widget grafico, dal più vecchio al più recente.
#[derive(Default)]
pub struct History {
    cpu: VecDeque<f32>,
    gpu: VecDeque<f32>,
    ram: VecDeque<f32>,
    down: VecDeque<f32>,
    up: VecDeque<f32>,
}

impl History {
    /// Da chiamare una volta al secondo, così il grafico scorre a velocità costante
    /// qualunque sia la frequenza di aggiornamento (e cambia pochi pixel per volta).
    pub fn push(&mut self, s: &Snapshot) {
        let ram = s.ram_used as f32 / s.ram_total.max(1) as f32;
        let gpu = s.gpu.as_ref().map_or(0.0, |g| g.usage / 100.0);
        for (q, v) in [
            (&mut self.cpu, s.cpu_usage / 100.0),
            (&mut self.gpu, gpu),
            (&mut self.ram, ram),
            (&mut self.down, s.net_down as f32),
            (&mut self.up, s.net_up as f32),
        ] {
            if q.len() == HISTORY {
                q.pop_front();
            }
            q.push_back(v);
        }
    }
}

/// Disegna tutti i widget, nell'ordine dato (gli ultimi sopra).
pub fn render<D: DrawTarget<Color = Rgb565>>(fb: &mut D, t: &Theme, widgets: &[Widget], s: &Snapshot, h: &History) {
    fb.clear(t.bg).ok();
    let mut c = Canvas { fb, t };
    for w in widgets {
        c.widget(w, s, h);
    }
}

/// Ultimo fotogramma, per non lasciare a schermo valori fermi che sembrano veri.
pub fn render_stopped<D: DrawTarget<Color = Rgb565>>(fb: &mut D, t: &Theme) {
    fb.clear(t.bg).ok();
    let size = fb.bounding_box().size;
    let (cx, cy) = (size.width as i32 / 2, size.height as i32 / 2);
    Canvas { fb, t }.text("Dashboard ferma", cx, cy - 15, &PROFONT_18_POINT, t.dim, Alignment::Center);
}

/// Avviso disegnato sopra l'ultimo fotogramma prima dello standby. Non si ripulisce lo
/// schermo: così cambia solo il riquadro centrale e l'invio sta nei ~2 s concessi da Windows.
pub fn render_standby<D: DrawTarget<Color = Rgb565>>(fb: &mut D, t: &Theme) {
    let size = fb.bounding_box().size;
    let (w, h) = (size.width.min(260), 70);
    let p = Panel { x: (size.width - w) as i32 / 2, y: (size.height - h) as i32 / 2, w, h };
    let mut c = Canvas { fb, t };
    // Solo il colore di fondo del tema sotto la scritta, così resta leggibile sopra i widget.
    c.fill(Rectangle::new(Point::new(p.x, p.y), Size::new(w, h)), t.bg);
    let cx = p.x + w as i32 / 2;
    c.text("PC in standby", cx, p.y + 14, &PROFONT_18_POINT, t.text, Alignment::Center);
    c.text(&format!("dalle {}", Local::now().format("%H:%M")), cx, p.y + 40, &PROFONT_12_POINT, t.dim, Alignment::Center);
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
    fn left(&self) -> i32 {
        self.x + 10
    }
    fn right(&self) -> i32 {
        self.x + self.w as i32 - 10
    }
    /// `true` se un elemento alto `need` che parte da `y` sta dentro il riquadro.
    fn fits(&self, y: i32, need: i32) -> bool {
        y + need <= self.y + self.h as i32 - 2
    }
}

struct Canvas<'a, D> {
    fb: &'a mut D,
    t: &'a Theme,
}

impl<D: DrawTarget<Color = Rgb565>> Canvas<'_, D> {
    fn widget(&mut self, w: &Widget, s: &Snapshot, h: &History) {
        let p = Panel { x: w.x, y: w.y, w: w.w, h: w.h };
        let t = self.t;
        match w.kind {
            Kind::Clock => self.clock(p),
            Kind::Cpu => self.cpu(p, s),
            Kind::Gpu => self.gpu(p, s),
            Kind::Ram => self.ram(p, s),
            Kind::Net => self.net(p, s),
            Kind::Disks => self.disks(p, s),
            Kind::CpuGraph => {
                self.card(p, "CPU", "", t.cpu, &format!("{:.0}%", s.cpu_usage));
                self.graph(p, t.cpu, &h.cpu, None, 1.0);
            }
            Kind::GpuGraph => {
                let Some(g) = &s.gpu else {
                    return self.no_gpu(p);
                };
                self.card(p, "GPU", "", t.gpu, &format!("{:.0}%", g.usage));
                self.graph(p, t.gpu, &h.gpu, None, 1.0);
            }
            Kind::RamGraph => {
                let frac = s.ram_used as f32 / s.ram_total.max(1) as f32;
                self.card(p, "RAM", "", t.ram, &format!("{:.0}%", frac * 100.0));
                self.graph(p, t.ram, &h.ram, None, 1.0);
            }
            Kind::NetGraph => {
                self.card(p, "RETE", "", t.net, "");
                self.text(&format!("v {}", rate(s.net_down)), p.right(), p.y + 4, &PROFONT_12_POINT, t.net, Alignment::Right);
                self.text(&format!("^ {}", rate(s.net_up)), p.right(), p.y + 19, &PROFONT_12_POINT, t.dim, Alignment::Right);
                // Scala automatica sul picco visibile, almeno 10 KB/s per non ingigantire il rumore.
                let visible = (p.right() - p.left()).max(0) as usize;
                let peak = h.down.iter().chain(&h.up).rev().take(visible * 2).copied().fold(10.0 * 1024.0, f32::max);
                self.graph(p, t.net, &h.down, Some(&h.up), peak);
            }
            Kind::Text => self.label(p, &w.text),
        }
    }

    fn clock(&mut self, p: Panel) {
        let now = Local::now();
        let day = ["lun", "mar", "mer", "gio", "ven", "sab", "dom"][now.weekday().num_days_from_monday() as usize];
        let time = format!("{:02}:{:02}:{:02}", now.hour(), now.minute(), now.second());
        let date = format!("{day} {:02}/{:02}", now.day(), now.month());
        self.text(&time, p.x + 4, p.y + 2, &PROFONT_24_POINT, self.t.clock, Alignment::Left);
        // Data a destra dell'ora se c'è posto, altrimenti sotto.
        if p.w >= 260 {
            self.text(&date, p.x + p.w as i32 - 4, p.y + 10, &PROFONT_12_POINT, self.t.dim, Alignment::Right);
        } else if p.h >= 48 {
            self.text(&date, p.x + 4, p.y + 32, &PROFONT_12_POINT, self.t.dim, Alignment::Left);
        }
    }

    /// Testo libero, centrato nel riquadro, con il carattere più grande che ci sta in altezza.
    fn label(&mut self, p: Panel, s: &str) {
        let font = [&PROFONT_24_POINT, &PROFONT_18_POINT, &PROFONT_12_POINT]
            .into_iter()
            .find(|f| f.character_size.height <= p.h)
            .unwrap_or(&PROFONT_12_POINT);
        let y = p.y + (p.h as i32 - font.character_size.height as i32) / 2;
        self.text(s, p.x + p.w as i32 / 2, y, font, self.t.text, Alignment::Center);
    }

    fn cpu(&mut self, p: Panel, s: &Snapshot) {
        let t = self.t;
        self.card(p, "CPU", &s.cpu_name, t.cpu, &format!("{:.0}%", s.cpu_usage));
        let mut y = p.y + 40;
        if !p.fits(y, 14) {
            return;
        }
        self.bar(p, y, 14, s.cpu_usage / 100.0, t.cpu);
        y += 22;
        let chars = |n: usize| width(&"x".repeat(n), &PROFONT_12_POINT);
        // Tachimetro a destra, alto quanto barre dei core e testo insieme. In basso è aperto,
        // quindi il diametro può superare l'altezza disponibile. Serve posto a sinistra per i GHz.
        let room = p.y + p.h as i32 - 6 - y;
        let dia = ((room as f32 / GAUGE_HEIGHT) as i32).min((p.right() - p.left()) / 3);
        let mut left = p;
        let gauge = dia >= 44 && p.right() - p.left() - dia - 8 >= chars(8);
        if gauge {
            self.gauge(p.right() - dia, y, dia, s.cpu_temp);
            left.w -= dia as u32 + 8;
        }
        // Le barre dei core solo se resta posto anche per la riga di testo sotto.
        if p.fits(y, 32 + LINE) {
            self.core_bars(left, y, 24, &s.cpu_cores);
            y += 32;
        }
        if p.fits(y, LINE) {
            self.text(&format!("{:.2} GHz", s.cpu_ghz), p.left(), y, &PROFONT_12_POINT, t.dim, Alignment::Left);
            if !gauge {
                // Senza posto per il tachimetro la temperatura resta scritta.
                let temp = s.cpu_temp.map_or("--C".into(), |c| format!("{c:.0}C"));
                let color = if s.cpu_temp.is_some_and(|c| c >= HOT_CPU) { t.hot } else { t.dim };
                self.text(&temp, p.right(), y, &PROFONT_12_POINT, color, Alignment::Right);
            } else if chars(8 + 1 + 8) <= left.right() - left.left() {
                let busiest = s.cpu_cores.iter().copied().reduce(f32::max).unwrap_or(0.0);
                self.text(&format!("max {busiest:.0}%"), left.right(), y, &PROFONT_12_POINT, t.dim, Alignment::Right);
            }
        }
    }

    /// Tachimetro della temperatura: arco di 270° aperto in basso che si riempie in senso
    /// orario, con la zona calda segnata sul fondo come il fuorigiri di un contagiri.
    fn gauge(&mut self, x: i32, y: i32, dia: i32, temp: Option<f32>) {
        let t = self.t;
        // Gradi interi: l'arco cambia solo insieme al numero e si inviano meno pixel.
        let temp = temp.map(f32::round);
        let frac = |c: f32| ((c - GAUGE_MIN) / (GAUGE_MAX - GAUGE_MIN)).clamp(0.0, 1.0);
        let (value, redline) = (temp.map_or(0.0, frac), frac(HOT_CPU));
        let hot = temp.is_some_and(|c| c >= HOT_CPU);
        let r = dia as f32 / 2.0;
        let thick = (r * 0.24).max(5.0);
        for py in 0..(dia as f32 * GAUGE_HEIGHT).ceil() as i32 {
            for px in 0..dia {
                let (dx, dy) = (px as f32 + 0.5 - r, py as f32 + 0.5 - r);
                let d = dx.hypot(dy);
                // Copertura del pixel, per bordi senza scalini.
                let cover = (r - d + 0.5).min(d - (r - thick) + 0.5).clamp(0.0, 1.0);
                // Posizione lungo l'arco: 0 in basso a sinistra, 1 in basso a destra.
                let pos = (dy.atan2(dx).to_degrees() - 135.0).rem_euclid(360.0) / 270.0;
                if cover == 0.0 || pos > 1.0 {
                    continue;
                }
                // Tacche separate nei temi a blocchetti.
                if t.bar_style == BarStyle::Segmented && (pos * GAUGE_TICKS).fract() > 0.75 {
                    continue;
                }
                let color = if pos < value {
                    match t.bar_style {
                        _ if hot => t.hot,
                        BarStyle::Gradient(end) => lerp(t.cpu, end, pos),
                        _ => t.cpu,
                    }
                } else if pos >= redline {
                    lerp(t.track, t.hot, 0.45)
                } else {
                    t.track
                };
                self.fill(Rectangle::new(Point::new(x + px, y + py), Size::new(1, 1)), lerp(t.card, color, cover));
            }
        }
        let text = temp.map_or("--".into(), |c| format!("{c:.0}"));
        // Il carattere più grande che sta dentro l'anello.
        let inner = 2.0 * (r - thick) - 4.0;
        let font = [&PROFONT_24_POINT, &PROFONT_18_POINT, &PROFONT_12_POINT]
            .into_iter()
            .find(|f| (width(&text, f) as f32).hypot(f.character_size.height as f32 * 0.6) <= inner)
            .unwrap_or(&PROFONT_12_POINT);
        // Un po' sopra il centro, per staccarsi dall'unità.
        let (cx, cy) = (x + dia / 2, y + dia / 2 - 2);
        let color = if hot { t.hot } else { t.text };
        self.text(&text, cx, cy - font.character_size.height as i32 / 2, font, color, Alignment::Center);
        // L'unità sta nell'apertura in basso.
        self.text("C", cx, y + (dia as f32 * GAUGE_HEIGHT) as i32 - 11, &PROFONT_12_POINT, t.dim, Alignment::Center);
    }

    /// Una mini-barra verticale per core logico, riempita dal basso.
    fn core_bars(&mut self, p: Panel, y: i32, h: u32, cores: &[f32]) {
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
            self.meter(Rectangle::new(Point::new(x, y), Size::new(bw as u32, h)), load / 100.0, self.t.cpu, true);
        }
    }

    fn no_gpu(&mut self, p: Panel) {
        self.card(p, "GPU", "", self.t.gpu, "");
        if p.fits(p.y + 40, LINE) {
            self.text("NVML non disponibile", p.left(), p.y + 40, &PROFONT_12_POINT, self.t.dim, Alignment::Left);
        }
    }

    fn gpu(&mut self, p: Panel, s: &Snapshot) {
        let t = self.t;
        let Some(g) = &s.gpu else {
            return self.no_gpu(p);
        };
        let name = g.name.trim_start_matches("NVIDIA ").trim_start_matches("GeForce ");
        self.card(p, "GPU", name, t.gpu, &format!("{:.0}%", g.usage));
        let mut y = p.y + 40;
        if !p.fits(y, 14) {
            return;
        }
        self.bar(p, y, 14, g.usage / 100.0, t.gpu);
        y += 22;
        if p.fits(y, LINE) {
            let temp_color = if g.temp >= 80 { t.hot } else { t.dim };
            self.text(&format!("{} C", g.temp), p.left(), y, &PROFONT_12_POINT, temp_color, Alignment::Left);
            self.text(&format!("{:.0} W", g.power_w), p.right(), y, &PROFONT_12_POINT, t.dim, Alignment::Right);
            y += 22;
        }
        if p.fits(y, 27) {
            let (used, total) = (g.mem_used as f64 / GIB, g.mem_total as f64 / GIB);
            self.text(&format!("VRAM {used:.1} / {total:.1} GB"), p.left(), y, &PROFONT_12_POINT, t.dim, Alignment::Left);
            self.bar(p, y + 22, 5, (used / total) as f32, t.gpu);
        }
    }

    fn ram(&mut self, p: Panel, s: &Snapshot) {
        let t = self.t;
        let frac = s.ram_used as f32 / s.ram_total.max(1) as f32;
        self.card(p, "RAM", "", t.ram, &format!("{:.0}%", frac * 100.0));
        let y = p.y + 40;
        if !p.fits(y, 14) {
            return;
        }
        self.bar(p, y, 14, frac, t.ram);
        if p.fits(y + 22, LINE) {
            let (used, total) = (s.ram_used as f64 / GIB, s.ram_total as f64 / GIB);
            self.text(&format!("{used:.1} / {total:.1} GB"), p.left(), y + 22, &PROFONT_12_POINT, t.dim, Alignment::Left);
        }
    }

    fn net(&mut self, p: Panel, s: &Snapshot) {
        let t = self.t;
        self.card(p, "RETE", "", t.net, "");
        let (down, up) = (format!("v {}", rate(s.net_down)), format!("^ {}", rate(s.net_up)));
        // Download e upload sulla stessa riga se il riquadro è largo, altrimenti uno sotto l'altro.
        if p.w >= 200 {
            self.text(&down, p.left(), p.y + 36, &PROFONT_12_POINT, t.text, Alignment::Left);
            self.text(&up, p.right(), p.y + 36, &PROFONT_12_POINT, t.text, Alignment::Right);
        } else {
            self.text(&down, p.left(), p.y + 36, &PROFONT_12_POINT, t.text, Alignment::Left);
            if p.fits(p.y + 56, LINE) {
                self.text(&up, p.left(), p.y + 56, &PROFONT_12_POINT, t.text, Alignment::Left);
            }
        }
    }

    /// Una riga per disco (nome, usato / totale) con barra sottile, finché c'è posto.
    fn disks(&mut self, p: Panel, s: &Snapshot) {
        let t = self.t;
        self.card(p, "DISCHI", "", t.net, "");
        for (i, (mount, used, total)) in s.disks.iter().enumerate() {
            let dy = p.y + 40 + i as i32 * 26;
            if !p.fits(dy, 22) {
                break;
            }
            let (u, tot) = (*used as f64 / GIB, *total as f64 / GIB);
            self.text(mount.trim_end_matches('\\'), p.left(), dy, &PROFONT_12_POINT, t.dim, Alignment::Left);
            self.text(&format!("{u:.0} / {tot:.0} GB"), p.right(), dy, &PROFONT_12_POINT, t.dim, Alignment::Right);
            self.bar(p, dy + 17, 5, (u / tot) as f32, t.net);
        }
    }

    /// Grafico ad area sotto l'intestazione del riquadro: un pixel per campione, il più
    /// recente a destra. `second` è una linea sovrapposta (l'upload nel grafico di rete).
    fn graph(&mut self, p: Panel, accent: Rgb565, series: &VecDeque<f32>, second: Option<&VecDeque<f32>>, max: f32) {
        let t = self.t;
        let (top, bottom) = (p.y + 40, p.y + p.h as i32 - 8);
        let gh = bottom - top;
        let n = p.right() - p.left();
        if gh < 8 || n < 2 {
            return;
        }
        // Griglia tratteggiata al 25, 50 e 75%.
        for q in 1..4 {
            let y = bottom - gh * q / 4;
            for x in (p.left()..p.right()).step_by(4) {
                self.fill(Rectangle::new(Point::new(x, y), Size::new(2, 1)), t.track);
            }
        }
        self.fill(Rectangle::new(Point::new(p.left(), bottom), Size::new(n as u32, 1)), t.track);
        let height = |v: f32| ((v / max).clamp(0.0, 1.0) * gh as f32).round() as i32;
        let area = lerp(t.card, accent, 0.4);
        for (i, &v) in series.iter().rev().take(n as usize).enumerate() {
            let x = p.right() - 1 - i as i32;
            let hv = height(v);
            if hv > 0 {
                self.fill(Rectangle::new(Point::new(x, bottom - hv), Size::new(1, hv as u32)), area);
                let top_color = if v / max >= 0.9 && max <= 1.0 { t.hot } else { accent };
                self.fill(Rectangle::new(Point::new(x, bottom - hv), Size::new(1, 2.min(hv) as u32)), top_color);
            }
        }
        if let Some(second) = second {
            for (i, &v) in second.iter().rev().take(n as usize).enumerate() {
                let hv = height(v);
                self.fill(Rectangle::new(Point::new(p.right() - 1 - i as i32, bottom - hv - 1), Size::new(1, 2)), t.text);
            }
        }
    }

    /// Riquadro con titolo colorato a sinistra, eventuale sottotitolo piccolo accanto
    /// (es. il modello) e valore grande a destra.
    fn card(&mut self, p: Panel, title: &str, subtitle: &str, accent: Rgb565, value: &str) {
        let t = self.t;
        let shape = RoundedRectangle::with_equal_corners(Rectangle::new(Point::new(p.x, p.y), Size::new(p.w, p.h)), Size::new(t.radius, t.radius));
        match t.card_style {
            CardStyle::Filled => {
                shape.into_styled(PrimitiveStyle::with_fill(t.card)).draw(self.fb).ok();
                self.fill(Rectangle::new(Point::new(p.x, p.y + 8), Size::new(3, p.h.saturating_sub(16))), accent);
            }
            CardStyle::Outline => {
                let style = PrimitiveStyleBuilder::new().fill_color(t.card).stroke_color(accent).stroke_width(1).build();
                shape.into_styled(style).draw(self.fb).ok();
            }
        }
        self.text(title, p.left(), p.y + 8, &PROFONT_18_POINT, accent, Alignment::Left);
        self.text(value, p.right(), p.y + 4, &PROFONT_24_POINT, t.text, Alignment::Right);
        if !subtitle.is_empty() {
            // Spazio tra il titolo e il valore più largo possibile ("100%"), così il
            // sottotitolo non cambia lunghezza quando cambia il valore.
            let x = p.left() + width(title, &PROFONT_18_POINT) + 8;
            let end = p.right() - width("100%", &PROFONT_24_POINT) - 6;
            let max_chars = ((end - x) / width("x", &PROFONT_12_POINT)).max(0) as usize;
            // Meglio niente che un moncherino di due lettere nei riquadri stretti.
            if max_chars >= 8 {
                let fitted: String = subtitle.chars().take(max_chars).collect();
                self.text(fitted.trim_end(), x, p.y + 14, &PROFONT_12_POINT, t.dim, Alignment::Left);
            }
        }
    }

    /// Barra orizzontale a tutta larghezza del riquadro.
    fn bar(&mut self, p: Panel, y: i32, h: u32, frac: f32, color: Rgb565) {
        let full = (p.right() - p.left()).max(1) as u32;
        self.meter(Rectangle::new(Point::new(p.left(), y), Size::new(full, h)), frac, color, false);
    }

    /// Indicatore nello stile del tema, riempito da sinistra (o dal basso se `vertical`);
    /// diventa del colore di allarme oltre il 90%.
    fn meter(&mut self, r: Rectangle, frac: f32, color: Rgb565, vertical: bool) {
        let t = self.t;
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
        match t.bar_style {
            BarStyle::Solid => {
                self.fill(r, t.track);
                if filled > 0 {
                    self.fill(span(0, filled), color);
                }
            }
            BarStyle::Segmented => {
                // Gli spazi tra i blocchi lasciano vedere il riquadro sotto.
                let (seg, gap) = if vertical { (2, 1) } else { (6, 2) };
                for a in (0..len).step_by((seg + gap) as usize) {
                    let b = (a + seg).min(len);
                    let lit = a + (b - a) / 2 < filled;
                    self.fill(span(a, b), if lit { color } else { t.track });
                }
            }
            BarStyle::Gradient(end) => {
                self.fill(r, t.track);
                if hot {
                    self.fill(span(0, filled), color);
                    return;
                }
                // Il colore dipende dalla posizione lungo tutta la barra, non dal valore:
                // salendo si scopre la sfumatura invece di comprimerla.
                for i in 0..filled {
                    self.fill(span(i, i + 1), lerp(color, end, i as f32 / (len - 1).max(1) as f32));
                }
            }
        }
    }

    fn fill(&mut self, r: Rectangle, c: Rgb565) {
        r.into_styled(PrimitiveStyle::with_fill(c)).draw(self.fb).ok();
    }

    fn text(&mut self, s: &str, x: i32, y: i32, font: &MonoFont<'static>, color: Rgb565, align: Alignment) {
        let style = TextStyleBuilder::new().alignment(align).baseline(Baseline::Top).build();
        Text::with_text_style(s, Point::new(x, y), MonoTextStyle::new(font, color), style).draw(self.fb).ok();
    }
}

fn width(s: &str, font: &MonoFont<'static>) -> i32 {
    let n = s.chars().count() as i32;
    n * font.character_size.width as i32 + (n - 1).max(0) * font.character_spacing as i32
}

fn lerp(a: Rgb565, b: Rgb565, k: f32) -> Rgb565 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Rgb565::new(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

fn rate(bytes_per_sec: f64) -> String {
    match bytes_per_sec {
        b if b >= 1024.0 * 1024.0 => format!("{:.1} MB/s", b / 1024.0 / 1024.0),
        b => format!("{:.0} KB/s", b / 1024.0),
    }
}
