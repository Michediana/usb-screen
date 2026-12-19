//! Mette nell'exe l'icona dell'app (vedi `src/icon.rs`), così la mostrano Esplora file,
//! la barra delle applicazioni e il tray. Il file .ico viene generato qui a ogni build.

#[path = "src/icon.rs"]
#[allow(dead_code)]
mod icon;

use std::path::PathBuf;

/// Dimensioni incluse: Windows sceglie la più adatta alla scala dello schermo.
const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("usb-screen.ico");
    std::fs::write(&ico, ico_bytes()).expect("scrittura dell'icona");
    let mut res = winresource::WindowsResource::new();
    // ID 1: è quella che Windows usa per l'exe e che il tray carica (vedi `src/tray.rs`).
    res.set_icon_with_id(ico.to_str().unwrap(), "1");
    res.set("FileDescription", "USB Screen");
    res.set("ProductName", "USB Screen");
    // Senza questo Windows fa credere al processo di avere uno schermo al 100%: il tray
    // caricherebbe l'icona a 16 px e Explorer la ingrandirebbe, sgranandola.
    res.set_manifest(MANIFEST);
    res.compile().expect("compilazione delle risorse (serve rc.exe del Windows SDK)");
}

/// Consapevole del DPI per monitor (lo stesso che egui imposta per il pannello).
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;

/// File .ico con un'immagine BMP a 32 bit (con trasparenza) per ogni dimensione.
fn ico_bytes() -> Vec<u8> {
    let images: Vec<Vec<u8>> = SIZES.iter().map(|&s| bmp_entry(s)).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (&s, img) in SIZES.iter().zip(&images) {
        let side = if s >= 256 { 0 } else { s as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend_from_slice(&img);
    }
    out
}

fn bmp_entry(size: u32) -> Vec<u8> {
    let rgba = icon::rgba(size);
    let mask_row = size.div_ceil(32) * 4;
    let mut out = Vec::new();
    // BITMAPINFOHEADER: l'altezza è doppia perché comprende la maschera AND.
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&(2 * size as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(size * size * 4 + mask_row * size).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    // Pixel BGRA dal basso verso l'alto.
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    // Maschera AND tutta a zero: la trasparenza la dà il canale alfa.
    out.resize(out.len() + (mask_row * size) as usize, 0);
    out
}
