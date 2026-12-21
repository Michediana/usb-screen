//! Pannello di controllo della dashboard: avvio/arresto, impostazioni, avvio automatico
//! e editor del layout.
//!
//! Uso: usb-screen            (apre la finestra)
//!      usb-screen --avvio    (avvia la dashboard con le impostazioni salvate ed esce;
//!                                      è il comando registrato per l'avvio con Windows)

mod autostart;
mod dashboard;
mod editor;
mod settings;

use eframe::egui::{self, Color32, RichText};
use embedded_graphics::pixelcolor::{Rgb565, RgbColor};
use crate::sensore;
use editor::Editor;
use settings::{Orientation, Settings};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use usb_screen::cputemp_shared::Reader;
use usb_screen::theme;

const USB_VID: u16 = 0x1A86;
const USB_PID: u16 = 0x5722;

pub use autostart::FLAG as AUTOSTART_FLAG;

/// `usb-screen --avvio`: avvia la dashboard con le impostazioni salvate, se non è già attiva.
pub fn autostart() {
    if !dashboard::is_running() {
        dashboard::start(&Settings::load()).ok();
    }
}

/// Icona della finestra (barra del titolo e delle applicazioni), la stessa dell'exe.
fn app_icon() -> egui::IconData {
    const SIZE: u32 = 64;
    egui::IconData { rgba: crate::icon::rgba(SIZE), width: SIZE, height: SIZE }
}

pub fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([640.0, 860.0]).with_min_inner_size([520.0, 600.0]).with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native("USB Screen", options, Box::new(|_| Ok(Box::new(Panel::new()))))
}

#[derive(PartialEq)]
enum Tab {
    General,
    Layout,
}

struct Panel {
    tab: Tab,
    editor: Editor,
    /// Impostazioni in modifica e quelle salvate su disco, per sapere se c'è qualcosa da applicare.
    edit: Settings,
    saved: Settings,
    autostart: bool,
    /// Sensore della temperatura della CPU: installato, e ultimo valore letto.
    sensor: bool,
    cpu_temp: Option<f32>,
    temp_reader: Reader,
    ports: Vec<String>,
    detected: Option<String>,
    running: bool,
    log: String,
    last_poll: Instant,
    /// Avvio/arresto in corso su un altro thread (l'arresto può richiedere qualche secondo).
    job: Option<JoinHandle<Result<(), String>>>,
    message: Option<(String, bool)>,
}

impl Panel {
    fn new() -> Self {
        let saved = Settings::load();
        let mut panel = Self {
            tab: Tab::General,
            editor: Editor::new(),
            edit: saved.clone(),
            saved,
            autostart: autostart::is_enabled(),
            sensor: false,
            cpu_temp: None,
            temp_reader: Reader::default(),
            ports: Vec::new(),
            detected: None,
            running: false,
            log: String::new(),
            last_poll: Instant::now(),
            job: None,
            message: None,
        };
        panel.scan_ports();
        panel.poll();
        panel
    }

    fn scan_ports(&mut self) {
        let ports = serialport::available_ports().unwrap_or_default();
        self.detected = ports.iter().find_map(|p| match &p.port_type {
            serialport::SerialPortType::UsbPort(info) if info.vid == USB_VID && info.pid == USB_PID => Some(p.port_name.clone()),
            _ => None,
        });
        self.ports = ports.into_iter().map(|p| p.port_name).collect();
    }

    /// Stato della dashboard e coda del registro.
    fn poll(&mut self) {
        self.running = dashboard::is_running();
        self.sensor = sensore::is_installed();
        self.cpu_temp = self.temp_reader.read();
        let text = std::fs::read_to_string(settings::log_path()).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        self.log = lines[lines.len().saturating_sub(200)..].join("\n");
        self.last_poll = Instant::now();
    }

    fn spawn(&mut self, ok: &'static str, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.message = Some((ok.into(), false));
        self.job = Some(std::thread::spawn(f));
    }

    fn finish_job(&mut self) {
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            match self.job.take().unwrap().join() {
                Ok(Err(e)) => self.message = Some((e, true)),
                Err(_) => self.message = Some(("operazione interrotta".into(), true)),
                Ok(Ok(())) => self.message = None,
            }
            self.poll();
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        let busy = self.job.is_some();
        ui.horizontal(|ui| {
            ui.label("Dashboard:");
            if busy {
                ui.spinner();
            } else if self.running {
                ui.label(RichText::new("in esecuzione").color(Color32::from_rgb(90, 200, 90)).strong());
            } else {
                ui.label(RichText::new("ferma").color(Color32::GRAY).strong());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if self.running {
                        if ui.button("Ferma").clicked() {
                            self.spawn("Arresto in corso...", dashboard::stop);
                        }
                        if ui.button("Riavvia").clicked() {
                            let s = self.saved.clone();
                            self.spawn("Riavvio in corso...", move || dashboard::restart(&s));
                        }
                    } else if ui.button("Avvia").clicked() {
                        let s = self.saved.clone();
                        self.spawn("Avvio in corso...", move || dashboard::start(&s));
                    }
                });
            });
        });
        if let Some((msg, is_err)) = &self.message {
            let color = if *is_err { Color32::from_rgb(230, 90, 90) } else { ui.visuals().weak_text_color() };
            ui.label(RichText::new(msg).color(color));
        }
        ui.add_space(4.0);
        if ui.checkbox(&mut self.autostart, "Avvia con Windows").changed() {
            if let Err(e) = autostart::set_enabled(self.autostart) {
                self.message = Some((e, true));
            }
            self.autostart = autostart::is_enabled();
        }
        self.sensor_option(ui);
    }

    fn sensor_option(&mut self, ui: &mut egui::Ui) {
        // Se è già installato si deve poter rimuovere comunque.
        let available = sensore::is_supported() || self.sensor;
        ui.horizontal(|ui| {
            let mut on = self.sensor;
            let checkbox = ui
                .add_enabled(available && self.job.is_none(), egui::Checkbox::new(&mut on, "Temperatura della CPU"))
                .on_hover_text("Installa il driver PawnIO, se manca, e un piccolo sensore che parte con Windows.\nWindows chiede la conferma dell'amministratore.")
                .on_disabled_hover_text(if available { "Operazione in corso" } else { "Disponibile solo per CPU AMD Ryzen" });
            if checkbox.changed() {
                let text = if on { "Attivazione della temperatura CPU..." } else { "Rimozione del sensore..." };
                self.spawn(text, move || sensore::set_installed(on));
            }
            if self.sensor && self.job.is_none() {
                let text = self.cpu_temp.map_or("in attesa del sensore...".into(), |t| format!("{t:.0} °C"));
                ui.label(RichText::new(text).weak());
            }
        });
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("impostazioni").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Porta");
            ui.horizontal(|ui| {
                let auto = match &self.detected {
                    Some(p) => format!("Automatica ({p})"),
                    None => "Automatica (schermo non trovato)".into(),
                };
                egui::ComboBox::from_id_salt("porta")
                    .width(220.0)
                    .selected_text(self.edit.port.clone().unwrap_or_else(|| auto.clone()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.edit.port, None, auto);
                        for p in &self.ports {
                            ui.selectable_value(&mut self.edit.port, Some(p.clone()), p);
                        }
                    });
                if ui.button("Aggiorna").on_hover_text("Cerca di nuovo le porte seriali").clicked() {
                    self.scan_ports();
                }
            });
            ui.end_row();

            ui.label("Luminosità");
            ui.add(egui::Slider::new(&mut self.edit.brightness, 0..=100).suffix(" %"));
            ui.end_row();

            ui.label("Aggiornamento");
            ui.add(egui::Slider::new(&mut self.edit.hz, 1..=5).suffix(" Hz"));
            ui.end_row();

            ui.label("Tema");
            ui.horizontal(|ui| {
                let current = theme::find(&self.edit.theme).unwrap_or(&theme::ALL[0]);
                egui::ComboBox::from_id_salt("tema").width(220.0).selected_text(current.label).show_ui(ui, |ui| {
                    for t in &theme::ALL {
                        ui.horizontal(|ui| {
                            swatches(ui, t);
                            ui.selectable_value(&mut self.edit.theme, t.key.to_string(), t.label);
                        });
                    }
                });
                swatches(ui, current);
            });
            ui.end_row();

            ui.label("Orientamento");
            egui::ComboBox::from_id_salt("orientamento").width(220.0).selected_text(self.edit.orientation.label()).show_ui(ui, |ui| {
                for o in Orientation::ALL {
                    ui.selectable_value(&mut self.edit.orientation, o, o.label());
                }
            });
            ui.end_row();
        });

        ui.add_space(6.0);
        let changed = self.edit != self.saved;
        ui.horizontal(|ui| {
            let label = if self.running { "Salva e riavvia" } else { "Salva" };
            if ui.add_enabled(changed && self.job.is_none(), egui::Button::new(label)).clicked() {
                match self.edit.save() {
                    Ok(()) => {
                        self.saved = self.edit.clone();
                        if self.running {
                            let s = self.saved.clone();
                            self.spawn("Riavvio con le nuove impostazioni...", move || dashboard::restart(&s));
                        } else {
                            self.message = Some(("Impostazioni salvate.".into(), false));
                        }
                    }
                    Err(e) => self.message = Some((format!("salvataggio non riuscito: {e}"), true)),
                }
            }
            if ui.add_enabled(changed, egui::Button::new("Annulla")).clicked() {
                self.edit = self.saved.clone();
            }
        });
    }

    fn log(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Registro").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Apri cartella").clicked() {
                    std::process::Command::new("explorer").arg(settings::dir()).spawn().ok();
                }
            });
        });
        egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
            let text = if self.log.is_empty() { "(vuoto)" } else { &self.log };
            ui.label(RichText::new(text).monospace().small());
        });
    }
}

/// Anteprima dei colori principali di un tema.
fn swatches(ui: &mut egui::Ui, t: &theme::Theme) {
    ui.spacing_mut().item_spacing.x = 2.0;
    for c in [t.bg, t.card, t.cpu, t.gpu, t.ram, t.net] {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, color32(c));
    }
    ui.spacing_mut().item_spacing.x = 8.0;
}

fn color32(c: Rgb565) -> Color32 {
    Color32::from_rgb(c.r() << 3 | c.r() >> 2, c.g() << 2 | c.g() >> 4, c.b() << 3 | c.b() >> 2)
}

impl eframe::App for Panel {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.finish_job();
        if self.last_poll.elapsed() >= Duration::from_millis(500) {
            self.poll();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("USB Screen");
            ui.add_space(6.0);
            self.status(ui);
            ui.separator();
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::General, RichText::new("Impostazioni").strong());
                ui.selectable_value(&mut self.tab, Tab::Layout, RichText::new("Layout").strong());
            });
            ui.add_space(4.0);
            match self.tab {
                Tab::General => {
                    self.settings(ui);
                    ui.separator();
                    self.log(ui);
                }
                Tab::Layout => {
                    let theme = theme::find(&self.edit.theme).unwrap_or(&theme::ALL[0]);
                    let portrait = matches!(self.edit.orientation, Orientation::Portrait | Orientation::ReversePortrait);
                    self.editor.ui(ui, theme, portrait, self.running);
                }
            }
        });
    }
}
