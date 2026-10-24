//! Temi della dashboard: palette più stile di riquadri e barre.
//! Scelti con `tema=<chiave>` sulla riga di comando (o dal pannello).

use embedded_graphics::pixelcolor::Rgb565;

pub const fn rgb(r: u8, g: u8, b: u8) -> Rgb565 {
    Rgb565::new(r >> 3, g >> 2, b >> 3)
}

#[derive(Clone, Copy, PartialEq)]
pub enum CardStyle {
    /// Riquadro pieno con la striscia colorata a sinistra.
    Filled,
    /// Solo il bordo, nel colore della sezione.
    Outline,
}

#[derive(Clone, Copy, PartialEq)]
pub enum BarStyle {
    Solid,
    /// Blocchetti separati, accesi o spenti, come un vu-meter a LED.
    Segmented,
    /// Sfumatura dal colore della sezione a quello indicato.
    Gradient(Rgb565),
}

pub struct Theme {
    pub key: &'static str,
    #[allow(dead_code)] // usato solo dal pannello
    pub label: &'static str,
    pub bg: Rgb565,
    pub card: Rgb565,
    pub track: Rgb565,
    pub text: Rgb565,
    pub dim: Rgb565,
    pub clock: Rgb565,
    pub cpu: Rgb565,
    pub gpu: Rgb565,
    pub ram: Rgb565,
    pub net: Rgb565,
    /// Valori critici (oltre il 90%, temperatura alta).
    pub hot: Rgb565,
    pub card_style: CardStyle,
    pub bar_style: BarStyle,
    pub radius: u32,
}

pub const ALL: [Theme; 8] = [
    Theme {
        key: "notte",
        label: "Notte",
        bg: rgb(10, 12, 18),
        card: rgb(24, 28, 38),
        track: rgb(48, 54, 68),
        text: rgb(235, 238, 245),
        dim: rgb(140, 148, 165),
        clock: rgb(235, 238, 245),
        cpu: rgb(0, 200, 255),
        gpu: rgb(118, 200, 0),
        ram: rgb(190, 130, 255),
        net: rgb(255, 160, 40),
        hot: rgb(255, 70, 70),
        card_style: CardStyle::Filled,
        bar_style: BarStyle::Solid,
        radius: 8,
    },
    Theme {
        key: "neon",
        label: "Neon",
        bg: rgb(0, 0, 0),
        card: rgb(6, 2, 14),
        track: rgb(36, 18, 56),
        text: rgb(255, 255, 255),
        dim: rgb(170, 130, 210),
        clock: rgb(255, 0, 200),
        cpu: rgb(0, 255, 255),
        gpu: rgb(57, 255, 20),
        ram: rgb(255, 0, 200),
        net: rgb(255, 230, 0),
        hot: rgb(255, 40, 80),
        card_style: CardStyle::Outline,
        bar_style: BarStyle::Segmented,
        radius: 6,
    },
    Theme {
        key: "tramonto",
        label: "Tramonto (synthwave)",
        bg: rgb(18, 6, 34),
        card: rgb(38, 14, 62),
        track: rgb(66, 32, 96),
        text: rgb(255, 236, 250),
        dim: rgb(200, 150, 215),
        clock: rgb(255, 150, 220),
        cpu: rgb(255, 180, 0),
        gpu: rgb(0, 230, 255),
        ram: rgb(170, 100, 255),
        net: rgb(255, 110, 60),
        hot: rgb(255, 50, 50),
        card_style: CardStyle::Filled,
        bar_style: BarStyle::Gradient(rgb(255, 40, 160)),
        radius: 10,
    },
    Theme {
        key: "terminale",
        label: "Terminale",
        bg: rgb(0, 0, 0),
        card: rgb(0, 10, 2),
        track: rgb(0, 40, 12),
        text: rgb(170, 255, 170),
        dim: rgb(0, 150, 50),
        clock: rgb(0, 255, 70),
        cpu: rgb(0, 255, 70),
        gpu: rgb(120, 255, 120),
        ram: rgb(0, 210, 100),
        net: rgb(180, 255, 0),
        hot: rgb(255, 90, 40),
        card_style: CardStyle::Outline,
        bar_style: BarStyle::Segmented,
        radius: 0,
    },
    Theme {
        key: "ambra",
        label: "Fosfori ambra",
        bg: rgb(10, 5, 0),
        card: rgb(26, 14, 0),
        track: rgb(60, 32, 0),
        text: rgb(255, 190, 80),
        dim: rgb(170, 110, 30),
        clock: rgb(255, 190, 80),
        cpu: rgb(255, 176, 0),
        gpu: rgb(255, 140, 0),
        ram: rgb(255, 205, 70),
        net: rgb(235, 120, 0),
        hot: rgb(255, 60, 30),
        card_style: CardStyle::Filled,
        bar_style: BarStyle::Segmented,
        radius: 0,
    },
    Theme {
        key: "dracula",
        label: "Dracula",
        bg: rgb(30, 31, 41),
        card: rgb(48, 50, 66),
        track: rgb(30, 31, 41),
        text: rgb(248, 248, 242),
        dim: rgb(170, 175, 205),
        clock: rgb(255, 121, 198),
        cpu: rgb(139, 233, 253),
        gpu: rgb(80, 250, 123),
        ram: rgb(189, 147, 249),
        net: rgb(255, 184, 108),
        hot: rgb(255, 85, 85),
        card_style: CardStyle::Filled,
        bar_style: BarStyle::Solid,
        radius: 10,
    },
    Theme {
        key: "nord",
        label: "Nord",
        bg: rgb(46, 52, 64),
        card: rgb(59, 66, 82),
        track: rgb(76, 86, 106),
        text: rgb(236, 239, 244),
        dim: rgb(170, 180, 198),
        clock: rgb(236, 239, 244),
        cpu: rgb(136, 192, 208),
        gpu: rgb(163, 190, 140),
        ram: rgb(180, 142, 173),
        net: rgb(208, 135, 112),
        hot: rgb(191, 97, 106),
        card_style: CardStyle::Filled,
        bar_style: BarStyle::Gradient(rgb(94, 129, 172)),
        radius: 8,
    },
    Theme {
        key: "carta",
        label: "Carta (chiaro)",
        bg: rgb(232, 235, 240),
        card: rgb(255, 255, 255),
        track: rgb(214, 218, 226),
        text: rgb(20, 24, 32),
        dim: rgb(96, 104, 120),
        clock: rgb(20, 24, 32),
        cpu: rgb(0, 120, 215),
        gpu: rgb(50, 150, 0),
        ram: rgb(130, 70, 210),
        net: rgb(230, 120, 0),
        hot: rgb(220, 40, 40),
        card_style: CardStyle::Filled,
        bar_style: BarStyle::Solid,
        radius: 8,
    },
];

pub fn find(key: &str) -> Option<&'static Theme> {
    ALL.iter().find(|t| t.key.eq_ignore_ascii_case(key))
}
