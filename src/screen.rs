//! Protocollo seriale del Turing Smart Screen 3,5" (revisione A, seriale USB35INCHIPSV2).

use serialport::{FlowControl, SerialPort, SerialPortType};
use std::io::{self, Write};
use std::time::Duration;

/// Dimensioni fisiche del pannello in verticale.
const PANEL_W: u16 = 320;
const PANEL_H: u16 = 480;

/// Orientamenti gestiti direttamente dallo schermo (valori del protocollo).
#[derive(Clone, Copy, PartialEq)]
pub enum Orientation {
    Portrait = 0,
    ReversePortrait = 1,
    Landscape = 2,
    ReverseLandscape = 3,
}

impl Orientation {
    /// Larghezza e altezza logiche in questo orientamento.
    pub fn size(self) -> (u16, u16) {
        match self {
            Self::Portrait | Self::ReversePortrait => (PANEL_W, PANEL_H),
            Self::Landscape | Self::ReverseLandscape => (PANEL_H, PANEL_W),
        }
    }
}

const USB_VID: u16 = 0x1A86;
const USB_PID: u16 = 0x5722;

// Codici comando del protocollo "revisione A".
#[allow(dead_code)]
mod cmd {
    pub const RESET: u8 = 101;
    pub const CLEAR: u8 = 102;
    pub const SCREEN_OFF: u8 = 108;
    pub const SCREEN_ON: u8 = 109;
    pub const SET_BRIGHTNESS: u8 = 110;
    pub const SET_ORIENTATION: u8 = 121;
    pub const DISPLAY_BITMAP: u8 = 197;
}

/// Pausa tra un blocco di pixel e il successivo. Lo schermo non rispetta davvero il
/// controllo di flusso: se i dati arrivano troppo in fretta perde byte, confonde pixel
/// e comandi e l'immagine si corrompe.
const CHUNK_PAUSE: Duration = Duration::from_millis(1);

pub struct Screen {
    port: Box<dyn SerialPort>,
    /// Larghezza logica nell'orientamento attuale, usata per dimensionare i blocchi.
    width: u16,
}

impl Screen {
    /// Cerca lo schermo tra le porte seriali tramite VID/PID USB.
    pub fn find_port() -> Option<String> {
        serialport::available_ports().ok()?.into_iter().find_map(|p| match p.port_type {
            SerialPortType::UsbPort(info) if info.vid == USB_VID && info.pid == USB_PID => Some(p.port_name),
            _ => None,
        })
    }

    pub fn open(name: &str) -> serialport::Result<Self> {
        let port = serialport::new(name, 115_200)
            .flow_control(FlowControl::Hardware)
            .timeout(Duration::from_secs(2))
            .open()?;
        Ok(Self { port, width: PANEL_W })
    }

    /// Ogni comando è lungo 6 byte: coordinate impacchettate in 5 byte + codice comando.
    fn command(&mut self, cmd: u8, x: u16, y: u16, ex: u16, ey: u16) -> io::Result<()> {
        let buf = [
            (x >> 2) as u8,
            (((x & 3) << 6) + (y >> 4)) as u8,
            (((y & 15) << 4) + (ex >> 6)) as u8,
            (((ex & 63) << 2) + (ey >> 8)) as u8,
            (ey & 255) as u8,
            cmd,
        ];
        self.port.write_all(&buf)
    }

    pub fn screen_on(&mut self) -> io::Result<()> {
        self.command(cmd::SCREEN_ON, 0, 0, 0, 0)
    }

    /// A differenza degli altri comandi è lungo 16 byte: dopo i 6 standard
    /// seguono orientamento + 100, larghezza e altezza logiche (big endian), poi zeri.
    pub fn set_orientation(&mut self, o: Orientation) -> io::Result<()> {
        let (w, h) = o.size();
        let mut buf = [0u8; 16];
        buf[5] = cmd::SET_ORIENTATION;
        buf[6] = o as u8 + 100;
        buf[7..9].copy_from_slice(&w.to_be_bytes());
        buf[9..11].copy_from_slice(&h.to_be_bytes());
        self.width = w;
        self.port.write_all(&buf)
    }

    /// Luminosità in percentuale (0-100). Nel protocollo il valore è invertito: 0 = massima.
    pub fn set_brightness(&mut self, percent: u8) -> io::Result<()> {
        let level = 255 - (percent.min(100) as u16 * 255 / 100);
        self.command(cmd::SET_BRIGHTNESS, level, 0, 0, 0)
    }

    /// Disegna un rettangolo di pixel RGB565 (riga per riga, `w * h` valori).
    pub fn draw_bitmap(&mut self, x: u16, y: u16, w: u16, h: u16, pixels: &[u16]) -> io::Result<()> {
        debug_assert_eq!(pixels.len(), w as usize * h as usize);
        self.command(cmd::DISPLAY_BITMAP, x, y, x + w - 1, y + h - 1)?;
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        // Blocchi da (larghezza schermo × 8) byte, come l'implementazione Python di riferimento.
        for chunk in bytes.chunks(self.width as usize * 8) {
            self.port.write_all(chunk)?;
            self.port.flush()?;
            std::thread::sleep(CHUNK_PAUSE);
        }
        Ok(())
    }
}
