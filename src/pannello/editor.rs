//! Editor del layout: anteprima vera della dashboard (stesso codice di disegno, dati reali)
//! con i widget da selezionare, trascinare e ridimensionare.

use crate::settings;
use eframe::egui::{self, Button, Color32, CursorIcon, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, pos2, vec2};
use std::time::{Duration, Instant};
use usb_screen::draw::{self, History};
use usb_screen::frame::Frame;
use usb_screen::layout::{Kind, Layout, Widget};
use usb_screen::stats::{Snapshot, Stats};
use usb_screen::theme::Theme;

/// Passi che dividono esattamente sia 480 sia 320.
const GRIDS: [u32; 5] = [4, 8, 10, 16, 20];

pub struct Editor {
    saved: Layout,
    edit: Layout,
    selected: Option<usize>,
    drag: Option<Drag>,
    /// Griglia visibile: i widget si agganciano a passi di `grid` pixel, altrimenti si muovono liberi.
    show_grid: bool,
    grid: u32,
    /// Dati reali per l'anteprima, letti solo mentre l'editor è visibile.
    stats: Option<Stats>,
    snap: Option<Snapshot>,
    history: History,
    last_sample: Instant,
    texture: Option<TextureHandle>,
    /// Ciò che è disegnato ora nella texture: si ridisegna solo se cambia qualcosa.
    rendered: Option<(Vec<Widget>, &'static str, bool)>,
    message: Option<(String, bool)>,
}

#[derive(Clone)]
struct Drag {
    index: usize,
    resize: bool,
    start: Pos2,
    orig: Widget,
}

impl Editor {
    pub fn new() -> Self {
        let saved = Layout::load(&settings::layout_path());
        Self {
            edit: saved.clone(),
            saved,
            selected: None,
            drag: None,
            show_grid: true,
            grid: 8,
            stats: None,
            snap: None,
            history: History::default(),
            last_sample: Instant::now(),
            texture: None,
            rendered: None,
            message: None,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, theme: &'static Theme, portrait: bool, running: bool) {
        self.sample();
        let (sw, sh) = if portrait { (320, 480) } else { (480, 320) };
        if self.selected.is_some_and(|i| i >= self.edit.widgets(portrait).len()) {
            self.selected = None;
        }
        self.toolbar(ui, portrait, sw);
        ui.add_space(4.0);

        // Spazio per proprietà e pulsanti sotto l'anteprima.
        let avail = ui.available_size();
        let scale = (avail.x / sw as f32).min((avail.y - 120.0) / sh as f32).clamp(0.3, 2.0);
        self.refresh_texture(ui.ctx(), theme, portrait);
        ui.vertical_centered(|ui| self.canvas(ui, portrait, sw, sh, scale));
        self.keyboard(ui, portrait, sw, sh);

        ui.add_space(6.0);
        self.properties(ui, portrait, sw, sh);
        ui.add_space(6.0);
        self.buttons(ui, portrait, running);
    }

    /// Passo di aggancio: quello della griglia se visibile, altrimenti un pixel.
    fn step(&self) -> u32 {
        if self.show_grid { self.grid } else { 1 }
    }

    /// Un campione al secondo, come la dashboard.
    fn sample(&mut self) {
        if self.snap.is_some() && self.last_sample.elapsed() < Duration::from_secs(1) {
            return;
        }
        let snap = self.stats.get_or_insert_with(Stats::new).sample();
        self.history.push(&snap);
        self.snap = Some(snap);
        self.last_sample = Instant::now();
        self.rendered = None;
    }

    fn refresh_texture(&mut self, ctx: &egui::Context, theme: &'static Theme, portrait: bool) {
        let widgets = self.edit.widgets(portrait);
        let state = (widgets.clone(), theme.key, portrait);
        if self.texture.is_some() && self.rendered.as_ref() == Some(&state) {
            return;
        }
        let Some(snap) = &self.snap else { return };
        let (w, h) = if portrait { (320, 480) } else { (480, 320) };
        let mut frame = Frame::new((w as u16, h as u16));
        draw::render(&mut frame, theme, widgets, snap, &self.history);
        let rgb: Vec<u8> = frame
            .pixels()
            .iter()
            .flat_map(|&p| {
                let (r, g, b) = ((p >> 11) as u8 & 31, (p >> 5) as u8 & 63, p as u8 & 31);
                [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2]
            })
            .collect();
        let image = egui::ColorImage::from_rgb([w, h], &rgb);
        match &mut self.texture {
            Some(t) => t.set(image, TextureOptions::LINEAR),
            None => self.texture = Some(ctx.load_texture("anteprima", image, TextureOptions::LINEAR)),
        }
        self.rendered = Some(state);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, portrait: bool, sw: i32) {
        ui.horizontal(|ui| {
            ui.menu_button("Aggiungi widget", |ui| {
                for kind in Kind::ALL {
                    if ui.button(kind.label()).clicked() {
                        let (w, h) = kind.default_size();
                        let w = w.min(sw as u32);
                        let list = self.edit.widgets_mut(portrait);
                        list.push(Widget::new(kind, (sw - w as i32) / 2, 40, w, h));
                        self.selected = Some(list.len() - 1);
                        ui.close();
                    }
                }
            });
            let selected = self.selected;
            let list = self.edit.widgets_mut(portrait);
            if ui.add_enabled(selected.is_some(), Button::new("Elimina")).clicked() {
                list.remove(selected.unwrap());
                self.selected = None;
            }
            // L'ordine della lista è l'ordine di disegno: l'ultimo sta sopra.
            if ui.add_enabled(selected.is_some(), Button::new("In primo piano")).clicked() {
                let w = list.remove(selected.unwrap());
                list.push(w);
                self.selected = Some(list.len() - 1);
            }
            if ui.add_enabled(selected.is_some(), Button::new("Sullo sfondo")).clicked() {
                let w = list.remove(selected.unwrap());
                list.insert(0, w);
                self.selected = Some(0);
            }
            ui.separator();
            ui.checkbox(&mut self.show_grid, "Mostra griglia").on_hover_text("Con la griglia visibile i widget si agganciano alle sue linee");
            ui.add_enabled_ui(self.show_grid, |ui| {
                egui::ComboBox::from_id_salt("griglia").width(60.0).selected_text(format!("{} px", self.grid)).show_ui(ui, |ui| {
                    for g in GRIDS {
                        ui.selectable_value(&mut self.grid, g, format!("{g} px"));
                    }
                });
            });
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui, portrait: bool, sw: i32, sh: i32, scale: f32) {
        let (resp, painter) = ui.allocate_painter(vec2(sw as f32, sh as f32) * scale, Sense::click());
        let origin = resp.rect.min;
        if let Some(t) = &self.texture {
            painter.image(t.id(), resp.rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if resp.clicked() {
            self.selected = None;
        }
        if self.show_grid {
            // Una linea per passo, diradate se a questo zoom sarebbero troppo fitte.
            let mut step = self.grid;
            while (step as f32 * scale) < 6.0 {
                step *= 2;
            }
            let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 160, 255, 32));
            for x in (step..sw as u32).step_by(step as usize) {
                painter.vline(origin.x + x as f32 * scale, resp.rect.y_range(), stroke);
            }
            for y in (step..sh as u32).step_by(step as usize) {
                painter.hline(resp.rect.x_range(), origin.y + y as f32 * scale, stroke);
            }
        }
        let accent = ui.visuals().selection.stroke.color;
        let to_screen = |w: &Widget| Rect::from_min_size(origin + vec2(w.x as f32, w.y as f32) * scale, vec2(w.w as f32, w.h as f32) * scale);

        for (i, w) in self.edit.widgets(portrait).iter().enumerate() {
            let r = to_screen(w);
            let body = ui.interact(r, resp.id.with(("widget", i)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
            // Maniglia di ridimensionamento sull'angolo in basso a destra, registrata dopo
            // il corpo così ha la precedenza dove si sovrappongono.
            let handle_rect = Rect::from_center_size(r.max - vec2(3.0, 3.0), vec2(14.0, 14.0));
            let handle = ui.interact(handle_rect, resp.id.with(("resize", i)), Sense::drag()).on_hover_cursor(CursorIcon::ResizeNwSe);

            if body.clicked() || body.drag_started() || handle.drag_started() {
                self.selected = Some(i);
            }
            if body.drag_started() || handle.drag_started() {
                if let Some(start) = ui.input(|inp| inp.pointer.press_origin()) {
                    self.drag = Some(Drag { index: i, resize: handle.drag_started(), start, orig: w.clone() });
                }
            }

            let selected = self.selected == Some(i);
            let stroke = match (selected, body.hovered() || handle.hovered()) {
                (true, _) => Stroke::new(2.0, accent),
                (false, true) => Stroke::new(1.0, Color32::from_white_alpha(180)),
                (false, false) => Stroke::new(1.0, Color32::from_white_alpha(45)),
            };
            painter.rect_stroke(r, 0.0, stroke, StrokeKind::Outside);
            if selected || body.hovered() {
                let font = FontId::proportional(11.0);
                let galley = painter.layout_no_wrap(w.kind.label().into(), font, Color32::WHITE);
                let chip = Rect::from_min_size(r.min, galley.size() + vec2(8.0, 4.0));
                painter.rect_filled(chip, 2.0, if selected { accent } else { Color32::from_black_alpha(200) });
                painter.galley(chip.min + vec2(4.0, 2.0), galley, Color32::WHITE);
            }
            if selected {
                painter.rect_filled(Rect::from_center_size(r.max, vec2(8.0, 8.0)), 1.0, accent);
            }
        }

        let Some(d) = self.drag.clone() else { return };
        let (down, pos) = ui.input(|inp| (inp.pointer.primary_down(), inp.pointer.interact_pos()));
        let (Some(pos), true) = (pos, down) else {
            self.drag = None;
            return;
        };
        let g = self.step() as f32;
        let Some(w) = self.edit.widgets_mut(portrait).get_mut(d.index) else { return };
        let delta = (pos - d.start) / scale;
        let snap = |v: f32| ((v / g).round() * g) as i32;
        let (min_w, min_h) = d.orig.kind.min_size();
        if d.resize {
            // Si aggancia alla griglia il bordo, non la misura.
            w.w = (snap((d.orig.x + d.orig.w as i32) as f32 + delta.x) - d.orig.x).min(sw - d.orig.x).max(min_w as i32) as u32;
            w.h = (snap((d.orig.y + d.orig.h as i32) as f32 + delta.y) - d.orig.y).min(sh - d.orig.y).max(min_h as i32) as u32;
        } else {
            w.x = snap(d.orig.x as f32 + delta.x).min(sw - w.w as i32).max(0);
            w.y = snap(d.orig.y as f32 + delta.y).min(sh - w.h as i32).max(0);
        }
    }

    /// Frecce per spostare il widget selezionato di un passo (Maiusc: ×10), Canc per eliminarlo.
    fn keyboard(&mut self, ui: &mut egui::Ui, portrait: bool, sw: i32, sh: i32) {
        let Some(i) = self.selected else { return };
        if ui.ctx().memory(|m| m.focused().is_some()) {
            return;
        }
        let (dx, dy, delete) = ui.input(|inp| {
            let step = self.step() as i32 * if inp.modifiers.shift { 10 } else { 1 };
            let axis = |neg, pos| (inp.key_pressed(pos) as i32 - inp.key_pressed(neg) as i32) * step;
            (axis(Key::ArrowLeft, Key::ArrowRight), axis(Key::ArrowUp, Key::ArrowDown), inp.key_pressed(Key::Delete))
        });
        let list = self.edit.widgets_mut(portrait);
        if delete {
            list.remove(i);
            self.selected = None;
        } else if dx != 0 || dy != 0 {
            let w = &mut list[i];
            w.x = (w.x + dx).min(sw - w.w as i32).max(0);
            w.y = (w.y + dy).min(sh - w.h as i32).max(0);
        }
    }

    fn properties(&mut self, ui: &mut egui::Ui, portrait: bool, sw: i32, sh: i32) {
        let Some(i) = self.selected else {
            ui.weak("Clicca un widget per selezionarlo, trascinalo per spostarlo, usa l'angolo in basso a destra per ridimensionarlo. Frecce: sposta, Canc: elimina.");
            return;
        };
        let w = &mut self.edit.widgets_mut(portrait)[i];
        let (min_w, min_h) = w.kind.min_size();
        ui.horizontal(|ui| {
            ui.strong(w.kind.label());
            ui.separator();
            ui.label("X");
            ui.add(egui::DragValue::new(&mut w.x).range(0..=(sw - w.w as i32).max(0)));
            ui.label("Y");
            ui.add(egui::DragValue::new(&mut w.y).range(0..=(sh - w.h as i32).max(0)));
            ui.label("Larghezza");
            ui.add(egui::DragValue::new(&mut w.w).range(min_w..=((sw - w.x) as u32).max(min_w)));
            ui.label("Altezza");
            ui.add(egui::DragValue::new(&mut w.h).range(min_h..=((sh - w.y) as u32).max(min_h)));
        });
        if w.kind == Kind::Text {
            ui.horizontal(|ui| {
                ui.label("Testo");
                ui.text_edit_singleline(&mut w.text);
            });
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui, portrait: bool, running: bool) {
        let changed = self.edit != self.saved;
        ui.horizontal(|ui| {
            let label = if running { "Salva e mostra sullo schermo" } else { "Salva" };
            if ui.add_enabled(changed, Button::new(label)).clicked() {
                self.message = Some(match self.edit.save(&settings::layout_path()) {
                    Ok(()) => {
                        self.saved = self.edit.clone();
                        let msg = if running { "Salvato: lo schermo si aggiorna entro un secondo." } else { "Salvato." };
                        (msg.into(), false)
                    }
                    Err(e) => (format!("salvataggio non riuscito: {e}"), true),
                });
            }
            if ui.add_enabled(changed, Button::new("Annulla")).clicked() {
                self.edit = self.saved.clone();
                self.message = None;
            }
            if ui.button("Predefinito").on_hover_text("Rimette la disposizione originale per questo orientamento").clicked() {
                *self.edit.widgets_mut(portrait) = Layout::default().widgets(portrait).clone();
                self.selected = None;
            }
        });
        if let Some((msg, is_err)) = &self.message {
            let color = if *is_err { Color32::from_rgb(230, 90, 90) } else { ui.visuals().weak_text_color() };
            ui.label(egui::RichText::new(msg).color(color));
        }
    }
}
