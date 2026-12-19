//! Impostazioni della dashboard, salvate in `%APPDATA%\usb-screen\impostazioni.txt`
//! come righe `chiave=valore` e tradotte negli argomenti di `usb-screen --dashboard`.

use usb_screen::theme;
use std::path::PathBuf;
use std::{fs, io};

#[derive(Clone, Copy, PartialEq)]
pub enum Orientation {
    Landscape,
    ReverseLandscape,
    Portrait,
    ReversePortrait,
}

impl Orientation {
    pub const ALL: [Self; 4] = [Self::Landscape, Self::ReverseLandscape, Self::Portrait, Self::ReversePortrait];

    pub fn label(self) -> &'static str {
        match self {
            Self::Landscape => "Orizzontale",
            Self::ReverseLandscape => "Orizzontale capovolto",
            Self::Portrait => "Verticale",
            Self::ReversePortrait => "Verticale capovolto",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Landscape => "orizzontale",
            Self::ReverseLandscape => "orizzontale-inv",
            Self::Portrait => "verticale",
            Self::ReversePortrait => "verticale-inv",
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Settings {
    /// `None` = ricerca automatica tramite VID/PID.
    pub port: Option<String>,
    pub brightness: u8,
    pub hz: u32,
    pub orientation: Orientation,
    /// Chiave di `theme::ALL`.
    pub theme: String,
}

/// Gli stessi valori predefiniti della riga di comando.
impl Default for Settings {
    fn default() -> Self {
        Self { port: None, brightness: 40, hz: 5, orientation: Orientation::Landscape, theme: theme::ALL[0].key.into() }
    }
}

impl Settings {
    /// Valori mancanti o non validi restano ai predefiniti.
    pub fn load() -> Self {
        let mut s = Self::default();
        let Ok(text) = fs::read_to_string(dir().join("impostazioni.txt")) else {
            return s;
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "porta" => s.port = (!value.is_empty() && value != "auto").then(|| value.to_string()),
                "luminosita" => s.brightness = value.parse().map_or(s.brightness, |b: u8| b.min(100)),
                "hz" => s.hz = value.parse().map_or(s.hz, |h: u32| h.clamp(1, 5)),
                "tema" if theme::find(value).is_some() => s.theme = value.to_string(),
                "orientamento" => s.orientation = Orientation::ALL.into_iter().find(|o| o.key() == value).unwrap_or(s.orientation),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(dir())?;
        let text = format!(
            "porta={}\nluminosita={}\nhz={}\norientamento={}\ntema={}\n",
            self.port.as_deref().unwrap_or("auto"),
            self.brightness,
            self.hz,
            self.orientation.key(),
            self.theme
        );
        fs::write(dir().join("impostazioni.txt"), text)
    }

    /// Argomenti per `usb-screen --dashboard` (vedi l'intestazione di `src/dashboard.rs`).
    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            self.brightness.to_string(),
            format!("hz={}", self.hz),
            format!("tema={}", self.theme),
            format!("layout={}", layout_path().display()),
        ];
        args.extend(self.port.clone());
        match self.orientation {
            Orientation::Landscape => {}
            Orientation::ReverseLandscape => args.push("inv".into()),
            Orientation::Portrait => args.push("v".into()),
            Orientation::ReversePortrait => args.extend(["v".into(), "inv".into()]),
        }
        args
    }
}

/// Cartella di impostazioni e registro.
pub fn dir() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("usb-screen")
}

/// Scritto dall'editor; la dashboard lo ricarica quando cambia.
pub fn layout_path() -> PathBuf {
    dir().join("layout.txt")
}

pub fn log_path() -> PathBuf {
    dir().join("dashboard.log")
}
