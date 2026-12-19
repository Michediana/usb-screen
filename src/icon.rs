//! Icona dell'app, disegnata via codice: un monitor bianco con un grafico luminoso su
//! un quadrato arrotondato con sfumatura indaco → ciano.
//!
//! Da qui escono tutte le versioni: `build.rs` la rende alle varie dimensioni e la mette
//! nell'exe (Esplora file, tray), il pannello la usa per la sua finestra. Nessuna dipendenza,
//! perché `build.rs` include questo file così com'è.

/// Pixel RGBA (non premoltiplicati), riga per riga dall'alto, di un'icona `size`×`size`.
pub fn rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    // Sotto i 32 px i tratti sottili vanno ingrossati, altrimenti spariscono.
    let px = 1.0 / s;
    let style = Style { line: f32::max(0.05, 1.3 * px), bezel: f32::max(0.045, 1.0 * px) };
    const N: u32 = 4; // campioni per lato in ogni pixel (antialiasing)
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0f32; 4];
            for sy in 0..N {
                for sx in 0..N {
                    let p = ((x as f32 + (sx as f32 + 0.5) / N as f32) / s, (y as f32 + (sy as f32 + 0.5) / N as f32) / s);
                    let c = sample(p, &style);
                    for i in 0..4 {
                        acc[i] += c[i];
                    }
                }
            }
            let n = (N * N) as f32;
            let a = acc[3] / n;
            let un = |v: f32| if a > 0.0 { (v / n / a * 255.0).round().clamp(0.0, 255.0) as u8 } else { 0 };
            out.extend_from_slice(&[un(acc[0]), un(acc[1]), un(acc[2]), (a * 255.0).round() as u8]);
        }
    }
    out
}

struct Style {
    line: f32,
    bezel: f32,
}

type Rgba = [f32; 4];

fn rgb(hex: u32) -> [f32; 3] {
    [((hex >> 16) & 0xff) as f32 / 255.0, ((hex >> 8) & 0xff) as f32 / 255.0, (hex & 0xff) as f32 / 255.0]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Stende `color` con opacità `alpha` sopra `dst` (colori premoltiplicati).
fn over(dst: Rgba, color: [f32; 3], alpha: f32) -> Rgba {
    let k = 1.0 - alpha;
    [color[0] * alpha + dst[0] * k, color[1] * alpha + dst[1] * k, color[2] * alpha + dst[2] * k, alpha + dst[3] * k]
}

/// Dentro il rettangolo [x0,x1]×[y0,y1] con angoli di raggio `r`.
fn in_rounded(p: (f32, f32), x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
    let dx = ((p.0 - cx).abs() - hx).max(0.0);
    let dy = ((p.1 - cy).abs() - hy).max(0.0);
    dx * dx + dy * dy <= r * r
}

fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
    let (dx, dy) = (p.0 - a.0 - abx * t, p.1 - a.1 - aby * t);
    (dx * dx + dy * dy).sqrt()
}

/// Punti del grafico (coordinate 0..1, y verso il basso).
const CHART: [(f32, f32); 5] = [(0.24, 0.585), (0.37, 0.49), (0.49, 0.545), (0.62, 0.40), (0.76, 0.35)];

fn chart_y(x: f32) -> Option<f32> {
    CHART.windows(2).find(|w| x >= w[0].0 && x <= w[1].0).map(|w| {
        let t = (x - w[0].0) / (w[1].0 - w[0].0);
        w[0].1 + (w[1].1 - w[0].1) * t
    })
}

/// Colore del punto `p` (premoltiplicato), dipinto strato per strato.
fn sample(p: (f32, f32), st: &Style) -> Rgba {
    let mut c: Rgba = [0.0; 4];
    // Sfondo: quadrato arrotondato con sfumatura diagonale.
    if !in_rounded(p, 0.03, 0.03, 0.97, 0.97, 0.22) {
        return c;
    }
    let t = (p.0 + p.1) / 2.0;
    c = over(c, mix(rgb(0x6366F1), rgb(0x06B6D4), t), 1.0);
    // Riflesso leggero nella metà alta.
    if p.1 < 0.5 {
        c = over(c, [1.0, 1.0, 1.0], 0.10 * (1.0 - p.1 / 0.5));
    }

    // Monitor: cornice bianca, piede e base.
    let (x0, y0, x1, y1) = (0.15, 0.22, 0.85, 0.70);
    let white = rgb(0xF8FAFC);
    if in_rounded(p, 0.445, 0.69, 0.555, 0.79, 0.0) || in_rounded(p, 0.33, 0.775, 0.67, 0.825, 0.025) {
        c = over(c, white, 1.0);
    }
    if !in_rounded(p, x0, y0, x1, y1, 0.075) {
        return c;
    }
    c = over(c, white, 1.0);
    let b = st.bezel;
    if !in_rounded(p, x0 + b, y0 + b, x1 - b, y1 - b, 0.045) {
        return c;
    }
    // Schermo scuro con il grafico.
    c = over(c, rgb(0x0F172A), 1.0);
    let line_color = mix(rgb(0x22D3EE), rgb(0xA3E635), (p.0 - 0.24) / 0.52);
    if let Some(ly) = chart_y(p.0) {
        if p.1 > ly {
            // Area sotto la linea, che sfuma verso il basso.
            let fade = 1.0 - ((p.1 - ly) / (y1 - b - ly)).clamp(0.0, 1.0);
            c = over(c, line_color, 0.35 * fade + 0.08);
        }
    }
    let d = CHART.windows(2).map(|w| dist_to_segment(p, w[0], w[1])).fold(f32::MAX, f32::min);
    if d <= st.line / 2.0 {
        c = over(c, line_color, 1.0);
    }
    // Pallino sull'ultimo valore.
    let last = CHART[CHART.len() - 1];
    let (dx, dy) = (p.0 - last.0, p.1 - last.1);
    if (dx * dx + dy * dy).sqrt() <= st.line * 1.1 {
        c = over(c, rgb(0xA3E635), 1.0);
    }
    c
}
