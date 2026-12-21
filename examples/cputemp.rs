//! Prova di lettura della temperatura della CPU: 5 secondi a riposo, 8 sotto carico,
//! 5 di raffreddamento. Da un terminale come amministratore: cargo run --example cputemp

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use usb_screen::cputemp::CpuTemp;

fn main() {
    let sensor = match CpuTemp::new() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Sensore non disponibile (PawnIO installato? amministratore?): {e}");
            std::process::exit(1);
        }
    };
    let stop = AtomicBool::new(false);
    sample(&sensor, "riposo", 5);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                let mut x = 1.0001f64;
                while !stop.load(Ordering::Relaxed) {
                    for _ in 0..10_000 {
                        x = std::hint::black_box(x.sqrt() * 1.0001 + 0.1);
                    }
                }
            });
        }
        sample(&sensor, "carico", 8);
        stop.store(true, Ordering::Relaxed);
    });
    sample(&sensor, "raffreddamento", 5);
}

fn sample(sensor: &CpuTemp, phase: &str, seconds: u32) {
    for _ in 0..seconds {
        std::thread::sleep(Duration::from_secs(1));
        let show = |r: std::io::Result<Option<f32>>| match r {
            Ok(Some(t)) => format!("{t:.1} °C"),
            Ok(None) => "assente".into(),
            Err(e) => format!("errore: {e}"),
        };
        println!(
            "{phase:<15} Tctl {}   CCD1 {}   CCD2 {}",
            show(sensor.read_celsius().map(Some)),
            show(sensor.read_ccd_celsius(0)),
            show(sensor.read_ccd_celsius(1)),
        );
    }
}
