//! Framebuffer in memoria: si disegna qui con embedded-graphics e allo schermo
//! si inviano solo le zone cambiate rispetto al fotogramma precedente.

use crate::screen::Screen;
use embedded_graphics::pixelcolor::{raw::RawU16, Rgb565};
use embedded_graphics::prelude::*;
use std::convert::Infallible;
use std::io;

/// Altezza delle fasce orizzontali usate per cercare le differenze.
const STRIPE: usize = 16;

pub struct Frame {
    w: usize,
    h: usize,
    buf: Vec<u16>,
    sent: Option<Vec<u16>>,
    /// Fascia da rimandare per intero al prossimo `flush`, anche se non è cambiata.
    forced: Option<usize>,
    next_forced: usize,
}

impl Frame {
    pub fn new((w, h): (u16, u16)) -> Self {
        let (w, h) = (w as usize, h as usize);
        Self { w, h, buf: vec![0; w * h], sent: None, forced: None, next_forced: 0 }
    }

    /// Pixel RGB565 riga per riga (usato dall'anteprima del pannello).
    pub fn pixels(&self) -> &[u16] {
        &self.buf
    }

    /// Al prossimo `flush` rimanda per intero la fascia successiva (a rotazione).
    /// Chiamato una volta al secondo, ripulisce tutto lo schermo da eventuali errori
    /// di trasmissione senza i ~2 s di blocco di un ridisegno completo.
    pub fn refresh_next_stripe(&mut self) {
        self.forced = Some(self.next_forced);
        self.next_forced = (self.next_forced + 1) % self.h.div_ceil(STRIPE);
    }

    /// Invia allo schermo le zone cambiate (tutto, la prima volta o dopo `invalidate`).
    /// Il collegamento è lento (~150 KB/s), quindi conta ogni pixel: in ogni fascia si
    /// mandano solo i tratti di colonne cambiate, ciascuno ristretto alle righe che
    /// cambiano davvero. Restituisce il numero di pixel inviati.
    pub fn flush(&mut self, screen: &mut Screen) -> io::Result<usize> {
        let Some(prev) = self.sent.take() else {
            self.send(screen, 0, self.w - 1, 0, self.h)?;
            self.sent = Some(self.buf.clone());
            return Ok(self.w * self.h);
        };
        let (w, h) = (self.w, self.h);
        let differs = |x: usize, y: usize| self.buf[y * w + x] != prev[y * w + x];
        let mut sent_px = 0;
        let forced = self.forced.take();
        for (i, y0) in (0..h).step_by(STRIPE).enumerate() {
            let y1 = (y0 + STRIPE).min(h);
            if forced == Some(i) {
                sent_px += self.send(screen, 0, w - 1, y0, y1)?;
                continue;
            }
            let changed: Vec<bool> = (0..w).map(|x| (y0..y1).any(|y| differs(x, y))).collect();
            for (a, b) in runs(&changed) {
                let mut rows = (y0..y1).filter(|&y| (a..=b).any(|x| differs(x, y)));
                let first = rows.next().unwrap();
                let last = rows.last().unwrap_or(first);
                sent_px += self.send(screen, a, b, first, last + 1)?;
            }
        }
        self.sent = Some(self.buf.clone());
        Ok(sent_px)
    }

    /// Rettangolo dalle colonne `x0..=x1` e dalle righe `y0..y1`.
    fn send(&self, screen: &mut Screen, x0: usize, x1: usize, y0: usize, y1: usize) -> io::Result<usize> {
        let w = self.w;
        let pixels: Vec<u16> = (y0..y1).flat_map(|y| &self.buf[y * w + x0..=y * w + x1]).copied().collect();
        screen.draw_bitmap(x0 as u16, y0 as u16, (x1 - x0 + 1) as u16, (y1 - y0) as u16, &pixels)?;
        Ok(pixels.len())
    }
}

/// Tratti di colonne cambiate (estremi inclusi). Due tratti separati da meno di `GAP`
/// colonne ferme si uniscono: un comando in più costa più di pochi pixel inutili.
fn runs(changed: &[bool]) -> Vec<(usize, usize)> {
    const GAP: usize = 8;
    let mut out: Vec<(usize, usize)> = Vec::new();
    for x in (0..changed.len()).filter(|&x| changed[x]) {
        match out.last_mut() {
            Some((_, end)) if x - *end <= GAP => *end = x,
            _ => out.push((x, x)),
        }
    }
    out
}

impl OriginDimensions for Frame {
    fn size(&self) -> Size {
        Size::new(self.w as u32, self.h as u32)
    }
}

impl DrawTarget for Frame {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(&mut self, pixels: I) -> Result<(), Infallible> {
        for Pixel(p, c) in pixels {
            if p.x >= 0 && p.y >= 0 && (p.x as usize) < self.w && (p.y as usize) < self.h {
                self.buf[p.y as usize * self.w + p.x as usize] = RawU16::from(c).into_inner();
            }
        }
        Ok(())
    }
}
