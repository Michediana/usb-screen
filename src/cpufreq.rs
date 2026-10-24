//! Frequenza reale della CPU dai contatori di prestazioni di Windows (PDH), senza driver.
//! Frequenza nominale × "% prestazioni processore" dà la frequenza effettiva, boost compreso.

use std::ptr::null;
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT_COUNTERVALUE,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
};

pub struct CpuFreq {
    query: PDH_HQUERY,
    nominal_mhz: PDH_HCOUNTER,
    performance: PDH_HCOUNTER,
}

impl CpuFreq {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut query = std::mem::zeroed();
            if PdhOpenQueryW(null(), 0, &mut query) != 0 {
                return None;
            }
            // Nomi inglesi: funzionano anche su Windows in italiano.
            let nominal_mhz = add_counter(query, r"\Processor Information(_Total)\Processor Frequency")?;
            let performance = add_counter(query, r"\Processor Information(_Total)\% Processor Performance")?;
            // "% Processor Performance" è un rapporto tra due campioni: serve una prima lettura.
            PdhCollectQueryData(query);
            Some(Self { query, nominal_mhz, performance })
        }
    }

    /// GHz dall'ultima chiamata (o dalla creazione).
    pub fn sample_ghz(&mut self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let mhz = value(self.nominal_mhz)?;
            let perf = value(self.performance)?;
            Some((mhz * perf / 100.0 / 1000.0) as f32)
        }
    }
}

unsafe fn add_counter(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut counter = unsafe { std::mem::zeroed() };
    (unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } == 0).then_some(counter)
}

unsafe fn value(counter: PDH_HCOUNTER) -> Option<f64> {
    let mut v: PDH_FMT_COUNTERVALUE = unsafe { std::mem::zeroed() };
    let ok = unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut v) } == 0;
    (ok && v.CStatus == 0).then(|| unsafe { v.Anonymous.doubleValue })
}
