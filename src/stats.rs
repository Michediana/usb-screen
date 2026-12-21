//! Raccolta dei parametri di sistema: CPU, RAM, dischi e rete con sysinfo, frequenza reale
//! dai contatori di Windows, GPU NVIDIA con NVML. Nessun programma esterno richiesto, tranne
//! il sensore facoltativo per la temperatura della CPU (vedi `cputemp_shared`).

use crate::cpufreq::CpuFreq;
use crate::cputemp_shared::Reader;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use nvml_wrapper::Nvml;
use std::time::Instant;
use sysinfo::{Disks, Networks, System};

pub struct Gpu {
    pub name: String,
    pub usage: f32,
    pub temp: u32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub power_w: f32,
}

pub struct Snapshot {
    pub cpu_name: String,
    pub cpu_usage: f32,
    pub cpu_ghz: f32,
    /// °C, `None` se il sensore non è attivo.
    pub cpu_temp: Option<f32>,
    /// Carico di ogni core logico, in percentuale.
    pub cpu_cores: Vec<f32>,
    pub ram_used: u64,
    pub ram_total: u64,
    pub gpu: Option<Gpu>,
    /// Byte al secondo.
    pub net_down: f64,
    pub net_up: f64,
    /// (punto di montaggio, spazio usato, spazio totale)
    pub disks: Vec<(String, u64, u64)>,
}

pub struct Stats {
    cpu_name: String,
    sys: System,
    networks: Networks,
    disks: Disks,
    freq: Option<CpuFreq>,
    cpu_temp: Reader,
    nvml: Option<Nvml>,
    last: Instant,
    last_disks: Instant,
}

impl Stats {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        Self {
            cpu_name: short_cpu_name(sys.cpus().first().map_or("", |c| c.brand())),
            sys,
            networks: Networks::new_with_refreshed_list(),
            disks: Disks::new_with_refreshed_list(),
            freq: CpuFreq::new(),
            cpu_temp: Reader::default(),
            // Se manca il driver NVIDIA la sezione GPU viene semplicemente nascosta.
            nvml: Nvml::init().ok(),
            last: Instant::now(),
            last_disks: Instant::now(),
        }
    }

    pub fn sample(&mut self) -> Snapshot {
        let elapsed = self.last.elapsed().as_secs_f64().max(0.001);
        self.last = Instant::now();

        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        self.networks.refresh(true);
        // Lo spazio su disco cambia lentamente: inutile interrogarlo a ogni fotogramma.
        if self.last_disks.elapsed().as_secs() >= 1 {
            self.disks.refresh(false);
            self.last_disks = Instant::now();
        }

        let (down, up) = self
            .networks
            .values()
            .fold((0, 0), |(d, u), n| (d + n.received(), u + n.transmitted()));

        // sysinfo su Windows riporta la frequenza base: si usa solo se PDH non è disponibile.
        let cpu_ghz = self.freq.as_mut().and_then(CpuFreq::sample_ghz).unwrap_or_else(|| {
            self.sys.cpus().iter().map(|c| c.frequency()).max().unwrap_or(0) as f32 / 1000.0
        });

        let mut disks: Vec<_> = self
            .disks
            .iter()
            .map(|d| {
                let total = d.total_space();
                (d.mount_point().display().to_string(), total - d.available_space(), total)
            })
            .filter(|(_, _, total)| *total > 0)
            .collect();
        disks.sort();

        Snapshot {
            cpu_name: self.cpu_name.clone(),
            cpu_usage: self.sys.global_cpu_usage(),
            cpu_ghz,
            cpu_temp: self.cpu_temp.read(),
            cpu_cores: self.sys.cpus().iter().map(|c| c.cpu_usage()).collect(),
            ram_used: self.sys.used_memory(),
            ram_total: self.sys.total_memory(),
            gpu: self.nvml.as_ref().and_then(read_gpu),
            net_down: down as f64 / elapsed,
            net_up: up as f64 / elapsed,
            disks,
        }
    }
}

/// "AMD Ryzen 7 5800X 8-Core Processor" → "Ryzen 7 5800X";
/// "Intel(R) Core(TM) i7-12700K CPU @ 3.60GHz" → "i7-12700K".
fn short_cpu_name(brand: &str) -> String {
    let brand = brand.split(" @ ").next().unwrap_or(brand);
    brand
        .split_whitespace()
        .filter(|w| {
            let lower = w.to_lowercase();
            !matches!(lower.as_str(), "amd" | "intel(r)" | "core(tm)" | "processor" | "cpu")
                && !lower.ends_with("-core")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn read_gpu(nvml: &Nvml) -> Option<Gpu> {
    let dev = nvml.device_by_index(0).ok()?;
    let mem = dev.memory_info().ok()?;
    Some(Gpu {
        name: dev.name().unwrap_or_else(|_| "GPU".into()),
        usage: dev.utilization_rates().map(|u| u.gpu as f32).unwrap_or(0.0),
        temp: dev.temperature(TemperatureSensor::Gpu).unwrap_or(0),
        mem_used: mem.used,
        mem_total: mem.total,
        power_w: dev.power_usage().map(|mw| mw as f32 / 1000.0).unwrap_or(0.0),
    })
}
