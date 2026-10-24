//! Disposizione dei widget sullo schermo, una per orizzontale e una per verticale.
//!
//! Formato del file (righe `widget x y larghezza altezza [testo]`, coordinate in pixel):
//!
//! ```text
//! [orizzontale]
//! orologio 6 2 468 32
//! cpu 6 38 232 120
//! [verticale]
//! ...
//! ```
//!
//! Una sezione assente usa la disposizione predefinita; i widget vengono disegnati
//! nell'ordine del file, quindi gli ultimi stanno sopra.

use std::path::Path;
use std::{fs, io};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Clock,
    Cpu,
    Gpu,
    Ram,
    Net,
    Disks,
    CpuGraph,
    GpuGraph,
    RamGraph,
    NetGraph,
    Text,
}

impl Kind {
    pub const ALL: [Self; 11] = [
        Self::Clock,
        Self::Cpu,
        Self::Gpu,
        Self::Ram,
        Self::Net,
        Self::Disks,
        Self::CpuGraph,
        Self::GpuGraph,
        Self::RamGraph,
        Self::NetGraph,
        Self::Text,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Clock => "orologio",
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::Ram => "ram",
            Self::Net => "rete",
            Self::Disks => "dischi",
            Self::CpuGraph => "grafico-cpu",
            Self::GpuGraph => "grafico-gpu",
            Self::RamGraph => "grafico-ram",
            Self::NetGraph => "grafico-rete",
            Self::Text => "testo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Clock => "Orologio",
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Ram => "RAM",
            Self::Net => "Rete",
            Self::Disks => "Dischi",
            Self::CpuGraph => "Grafico CPU",
            Self::GpuGraph => "Grafico GPU",
            Self::RamGraph => "Grafico RAM",
            Self::NetGraph => "Grafico rete",
            Self::Text => "Testo",
        }
    }

    /// Sotto questa misura il widget non ha senso (sopra si adatta, mostrando più o meno righe).
    pub fn min_size(self) -> (u32, u32) {
        match self {
            Self::Clock => (130, 30),
            Self::Text => (16, 14),
            Self::CpuGraph | Self::GpuGraph | Self::RamGraph | Self::NetGraph => (90, 60),
            _ => (110, 36),
        }
    }

    /// Misura di partenza quando viene aggiunto dall'editor.
    pub fn default_size(self) -> (u32, u32) {
        match self {
            Self::Clock => (300, 32),
            Self::Cpu | Self::Gpu => (232, 120),
            Self::Ram => (232, 86),
            Self::Net => (232, 58),
            Self::Disks => (232, 150),
            Self::CpuGraph | Self::GpuGraph | Self::RamGraph | Self::NetGraph => (232, 100),
            Self::Text => (160, 30),
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key().eq_ignore_ascii_case(key))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Widget {
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    /// Solo per `Kind::Text`.
    pub text: String,
}

impl Widget {
    pub fn new(kind: Kind, x: i32, y: i32, w: u32, h: u32) -> Self {
        let text = if kind == Kind::Text { "Testo".into() } else { String::new() };
        Self { kind, x, y, w, h, text }
    }

    fn parse(line: &str) -> Option<Self> {
        let mut it = line.split_whitespace();
        let kind = Kind::from_key(it.next()?)?;
        let mut n = || it.next()?.parse::<i32>().ok();
        let (x, y, w, h) = (n()?, n()?, n()?, n()?);
        let mut widget = Self::new(kind, x, y, w.max(1) as u32, h.max(1) as u32);
        if kind == Kind::Text {
            widget.text = it.collect::<Vec<_>>().join(" ");
        }
        Some(widget)
    }

    fn line(&self) -> String {
        let line = format!("{} {} {} {} {}", self.kind.key(), self.x, self.y, self.w, self.h);
        if self.text.is_empty() { line } else { format!("{line} {}", self.text) }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    pub landscape: Vec<Widget>,
    pub portrait: Vec<Widget>,
}

/// Le disposizioni originali della dashboard.
impl Default for Layout {
    fn default() -> Self {
        use Kind::*;
        Self {
            landscape: vec![
                Widget::new(Clock, 6, 2, 468, 32),
                Widget::new(Cpu, 6, 38, 232, 120),
                Widget::new(Ram, 6, 164, 232, 86),
                Widget::new(Net, 6, 256, 232, 58),
                Widget::new(Gpu, 242, 38, 232, 120),
                Widget::new(Disks, 242, 164, 232, 150),
            ],
            portrait: vec![
                Widget::new(Clock, 6, 2, 308, 32),
                Widget::new(Cpu, 6, 38, 308, 118),
                Widget::new(Gpu, 6, 162, 308, 118),
                Widget::new(Ram, 6, 286, 308, 80),
                Widget::new(Net, 6, 372, 120, 106),
                Widget::new(Disks, 130, 372, 184, 106),
            ],
        }
    }
}

impl Layout {
    pub fn widgets(&self, portrait: bool) -> &Vec<Widget> {
        if portrait { &self.portrait } else { &self.landscape }
    }

    pub fn widgets_mut(&mut self, portrait: bool) -> &mut Vec<Widget> {
        if portrait { &mut self.portrait } else { &mut self.landscape }
    }

    pub fn parse(text: &str) -> Self {
        let default = Self::default();
        let (mut landscape, mut portrait) = (None, None);
        let mut current: Option<&mut Vec<Widget>> = None;
        for line in text.lines().map(str::trim) {
            match line {
                "" => {}
                l if l.starts_with('#') => {}
                "[orizzontale]" => current = Some(landscape.insert(Vec::new())),
                "[verticale]" => current = Some(portrait.insert(Vec::new())),
                l => {
                    if let (Some(list), Some(w)) = (current.as_deref_mut(), Widget::parse(l)) {
                        list.push(w);
                    }
                }
            }
        }
        Self { landscape: landscape.unwrap_or(default.landscape), portrait: portrait.unwrap_or(default.portrait) }
    }

    /// File mancante o illeggibile: disposizione predefinita.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut text = String::from("# Layout della dashboard: widget x y larghezza altezza [testo]\n");
        for (name, list) in [("orizzontale", &self.landscape), ("verticale", &self.portrait)] {
            text += &format!("[{name}]\n");
            for w in list {
                text += &w.line();
                text.push('\n');
            }
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, text)
    }
}
