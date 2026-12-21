# Temp - Come leggere la temperatura della CPU

> **Realizzato** (dicembre 2026), con una differenza rispetto al piano qui sotto: gira come
> amministratore solo un piccolo processo sensore (`src/sensore.rs`), non la dashboard.
> L'avvio automatico della dashboard non è cambiato. PawnIO è incluso nell'eseguibile.

## Stato attuale del progetto

Il progetto legge alcuni dati della CPU ma **non legge la temperatura**:

- `src/cpufreq.rs` - legge solo la frequenza della CPU (GHz) tramite PDH di Windows.
- `src/stats.rs` - raccoglie le statistiche; con NVML legge la temperatura della **GPU**
  (`dev.temperature(TemperatureSensor::Gpu)` in `read_gpu`), ma non quella della CPU.

CPU del PC: **AMD Ryzen 7 5800X** (Zen 3, famiglia 19h).

## Cosa NON funziona (verificato)

- **NVML**: è la libreria NVIDIA, vede solo le GPU. `TemperatureSensor` ha solo la variante
  `Gpu`; `TemperatureSensor::Cpu` non esiste.
- **`GetSystemTemperature`**: questa API di Windows non esiste.
- **WMI `MSAcpi_ThermalZoneTemperature`** (è anche ciò che usa `sysinfo::Components` su Windows):
  richiede l'amministratore e spesso è vuota o restituisce un valore fisso della scheda madre,
  non la temperatura reale dei core.
- **WinRing0 / OpenHardwareMonitor**: Windows Defender blocca WinRing0 come driver vulnerabile.

Su Windows la temperatura reale si legge solo con un **driver kernel**, che accede ai registri
della CPU.

## Come fa il software originale del pannello (35inchENG)

`UsbMonitor.exe` (.NET) usa librerie commerciali a cui è stato cambiato il nome:

| File | Cos'è davvero |
|---|---|
| `msvcp140_1d.dll` | CPUID SDK (`cpuidsdk64.dll`) con il driver kernel `cpuz.sys` |
| `msvcr120d.dll` | `HWiNFO64.dll` (REALiX) |

In più usa `nvml.dll` per le GPU NVIDIA e, se è aperto, AIDA64. Per questo chiede di essere
avviato come amministratore. Sono SDK con licenza: **non riutilizzabili**.

## Soluzione scelta: PawnIO (open source)

[PawnIO](https://pawnio.eu) è un driver kernel firmato e open source, usato oggi da
LibreHardwareMonitor e FanControl. Non contiene codice per i singoli hardware: esegue piccoli
"moduli" firmati (da PawnIO.Modules) che fanno solo operazioni precise. Per i Ryzen il modulo è
**`AMDFamily17.bin`** (copre Zen, Zen 2, Zen 3 e Zen 4).

### Lettura della temperatura (Ryzen)

Si legge il registro SMN **`0x00059800`** (THM_TCON_CUR_TMP):

```text
raw  = leggi_smn(0x00059800)
temp = ((raw >> 21) & 0x7FF) * 0.125      // °C
if raw & (1 << 19) != 0 { temp -= 49.0 }  // range esteso
```

- Sul 5800X il valore Tctl coincide con Tdie: nessun offset da sottrarre.
- Opzionale: le temperature dei singoli CCD sono a `0x00059954 + n*4`
  (bit 11-0 × 0,125 − 49 °C; il CCD è presente se il bit 11 è attivo).
- Come riferimento, la stessa logica si trova in LibreHardwareMonitor
  (`Hardware/Cpu/Amd17Cpu.cs`).

### Uso di PawnIO da Rust

1. Installare PawnIO: `winget install namazso.PawnIO`, oppure si installa già insieme a
   LibreHardwareMonitor o FanControl.
2. Caricare dinamicamente `PawnIOLib.dll` (dalla cartella di installazione di PawnIO).
3. Aprire il driver con `pawnio_open`, caricare `AMDFamily17.bin` con `pawnio_load` e chiamare la
   funzione del modulo che legge l'SMN con `pawnio_execute`.
4. Se PawnIO manca o il processo non è amministratore, restituire `None`: il widget mostra
   "--" e il resto della dashboard funziona come prima.

> Da verificare durante l'implementazione: la firma esatta delle funzioni di `PawnIOLib.dll`, il
> nome della funzione SMN nel modulo `AMDFamily17` e dove distribuire il file `.bin` (va accanto
> all'eseguibile o nella cartella dati).

Dipendenze: nessun crate nuovo. Bastano le feature di windows-sys per `LoadLibraryW` e
`GetProcAddress` (`Win32_System_LibraryLoader`).

### Amministratore e avvio automatico

L'accesso al driver richiede che **il processo della dashboard** (`usb-screen.exe --dashboard`,
non il pannello, che è lo stesso eseguibile senza argomenti) giri come amministratore.

- Oggi l'avvio automatico usa la chiave `Run` di HKCU (`src/pannello/autostart.rs`). Da lì
  Windows **non** avvia programmi che richiedono l'elevazione.
- Bisogna passare all'**Utilità di pianificazione**: un'attività all'accesso dell'utente con
  "Esegui con i privilegi più elevati", creata dal pannello (una sola richiesta UAC).
- Senza amministratore la dashboard deve continuare a funzionare, senza la temperatura della CPU.

## Alternativa più semplice: LibreHardwareMonitor via WMI

Se non si vogliono gestire il driver e i permessi: tenere aperto LibreHardwareMonitor
(open source, MPL-2.0) e leggere da Rust il namespace WMI `root\LibreHardwareMonitor`
(`Sensor` con `SensorType = 'Temperature'`, per esempio "Core (Tctl/Tdie)"). Svantaggi:
serve un programma esterno sempre aperto e la feature WMI/COM di windows-sys.

## Modifiche al codice

1. **Nuovo `src/cputemp.rs`**: il wrapper PawnIO con `CpuTemp::new() -> Option<Self>` e
   `read_celsius(&mut self) -> Option<f32>`, sullo stesso stile di `cpufreq.rs`. Registrarlo in
   `src/lib.rs`.
2. **`src/stats.rs`**:
   - aggiungere `cpu_temp: Option<CpuTemp>` a `Stats`, inizializzato in `new()`;
   - aggiungere `cpu_temp: Option<f32>` a `Snapshot`, valorizzato in `sample()`.
3. **`src/draw.rs`**: mostrare la temperatura nel widget `cpu` (come fa già `gpu` con
   `t.hot` oltre una soglia, per esempio 85 °C) oppure in un widget dedicato.
4. **`src/layout.rs`** (solo se si fa un widget dedicato): nuova variante di `Kind`, aggiornare
   `Kind::ALL` (oggi `[Self; 11]`), `key()` e la disposizione predefinita.
5. **`src/pannello/editor.rs`**: l'elenco dei widget usa `Kind::ALL`, quindi basta controllare
   etichetta e dimensioni predefinite del nuovo widget.
6. **`src/pannello/autostart.rs`**: passare dalla chiave `Run` all'Utilità di pianificazione
   con i privilegi più elevati.

## Risultato atteso

1. La dashboard mostra la temperatura della CPU in °C, aggiornata a ogni campionamento.
2. Colore "caldo" oltre la soglia.
3. Senza PawnIO o senza amministratore viene mostrato "--" e nessun errore.
