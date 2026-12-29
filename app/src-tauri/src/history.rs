//! O histórico: uma leitura por minuto, guardada por 30 dias. Quem faz as contas é a tela.
//!
//! Um arquivo de texto por dia, uma lista JSON por linha. Antes das leituras, e quando muda, vem uma linha com a placa de
//! vídeo e os limites de temperatura que valem dali em diante.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use pcmon_core::Snapshot;
use serde::Serialize;
use tauri::State;
use tauri::ipc::Response;

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;
const DAY_MS: u64 = 24 * HOUR_MS;
/// Os 30 dias da tela e o pedaço do primeiro.
const KEPT_DAYS: u64 = 31;

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Parts {
    gpu: Option<String>,
    cpu_max: Option<f64>,
    gpu_max: Option<f64>,
}

impl Parts {
    fn of(snapshot: &Snapshot) -> Self {
        let gpu = snapshot.gpus.first();
        Self {
            gpu: gpu.map(|gpu| gpu.id.clone()),
            cpu_max: snapshot.cpu.temperature_max_c,
            gpu_max: gpu.and_then(|gpu| gpu.temperature_max_c),
        }
    }
}

/// Média, menor e maior de um minuto, com uma casa.
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    count: u32,
    total: f64,
    min: f64,
    max: f64,
}

impl Tally {
    fn add(&mut self, value: Option<f64>) {
        let Some(value) = value.filter(|value| value.is_finite()) else {
            return;
        };
        if self.count == 0 {
            (self.min, self.max) = (value, value);
        }
        self.count += 1;
        self.total += value;
        self.min = self.min.min(value);
        self.max = self.max.max(value);
    }

    fn finish(&self) -> Option<[f64; 3]> {
        let average = self.total / f64::from(self.count);
        (self.count > 0).then(|| [average, self.min, self.max].map(|v| (v * 10.0).round() / 10.0))
    }
}

/// Temperatura da placa e do processador, uso da placa e do processador, e memória em uso.
fn values(snapshot: &Snapshot) -> [Option<f64>; 5] {
    let gpu = snapshot.gpus.first();
    let memory = &snapshot.memory;
    let total = memory.total_bytes as f64;
    [
        gpu.and_then(|gpu| gpu.temperature_c),
        snapshot.cpu.temperature_c,
        gpu.and_then(|gpu| gpu.usage_pct),
        snapshot.cpu.usage_pct,
        (total > 0.0).then(|| memory.used_bytes as f64 / total * 100.0),
    ]
}

struct Minute {
    start_ms: u64,
    parts: Parts,
    tallies: [Tally; 5],
}

impl Minute {
    fn line(&self) -> String {
        let [a, b, c, d, e] = self.tallies.map(|tally| tally.finish());
        json_line(&(self.start_ms, a, b, c, d, e))
    }
}

fn json_line(value: &impl Serialize) -> String {
    let mut line = serde_json::to_string(value).unwrap_or_default();
    line.push('\n');
    line
}

#[derive(Default)]
struct Current {
    minute: Option<Minute>,
    /// O dia e as peças da última linha de peças escrita.
    written: Option<(u64, Parts)>,
}

pub struct History {
    folder: PathBuf,
    current: Mutex<Current>,
}

impl History {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            current: Mutex::default(),
        }
    }

    fn file(&self, day: u64) -> PathBuf {
        self.folder.join(format!("{day}.txt"))
    }

    /// Uma vez por segundo. Só escreve quando o minuto vira.
    pub fn add(&self, snapshot: &Snapshot) {
        let mut current = self.current.lock().unwrap();
        let start_ms = snapshot.timestamp_ms - snapshot.timestamp_ms % MINUTE_MS;
        let parts = Parts::of(snapshot);
        let same = |minute: &Minute| minute.start_ms == start_ms && minute.parts == parts;
        if !current.minute.as_ref().is_some_and(same) {
            self.write(&mut current);
        }
        let minute = current.minute.get_or_insert(Minute {
            start_ms,
            parts,
            tallies: [Tally::default(); 5],
        });
        for (tally, value) in minute.tallies.iter_mut().zip(values(snapshot)) {
            tally.add(value);
        }
    }

    /// O app está fechando: o minuto pela metade também vale.
    pub fn close(&self) {
        self.write(&mut self.current.lock().unwrap());
    }

    fn write(&self, current: &mut Current) {
        let Some(minute) = current.minute.take() else {
            return;
        };
        let day = minute.start_ms / DAY_MS;
        let last = current.written.as_ref();
        let mut text = String::new();
        if last.is_none_or(|(written, _)| *written != day) {
            self.forget_before(day.saturating_sub(KEPT_DAYS));
            // Se o PC desligou no meio de uma linha, ela não estraga a próxima.
            text.push('\n');
        }
        let written = (day, minute.parts.clone());
        if last != Some(&written) {
            text += &json_line(&minute.parts);
        }
        text += &minute.line();
        // Sem disco, este minuto fica de fora.
        let saved = fs::create_dir_all(&self.folder)
            .and_then(|()| {
                let mut options = OpenOptions::new();
                options.create(true).append(true).open(self.file(day))
            })
            .and_then(|mut file| file.write_all(text.as_bytes()));
        current.written = saved.is_ok().then_some(written);
    }

    /// Apaga os dias que já saíram da tela. Só mexe nos arquivos com nome de dia.
    fn forget_before(&self, first: u64) {
        for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let day = path
                .file_stem()
                .and_then(|name| name.to_str()?.parse().ok());
            if path.extension().is_some_and(|ext| ext == "txt")
                && day.is_some_and(|day: u64| day < first)
            {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// As linhas dos dias que tocam as últimas `hours`, com o minuto de agora no fim.
    fn read(&self, now_ms: u64, hours: u64) -> Vec<u8> {
        let current = self.current.lock().unwrap();
        let first = now_ms.saturating_sub(hours * HOUR_MS) / DAY_MS;
        let mut text = Vec::new();
        for day in first..=now_ms / DAY_MS {
            text.extend(fs::read(self.file(day)).unwrap_or_default());
        }
        if let Some(minute) = &current.minute {
            text.push(b'\n');
            text.extend(json_line(&minute.parts).into_bytes());
            text.extend(minute.line().into_bytes());
        }
        text
    }
}

#[tauri::command(async)]
pub fn read_history(history: State<Arc<History>>, hours: u32) -> Response {
    let hours = u64::from(hours).min(KEPT_DAYS * 24);
    Response::new(history.read(crate::sessions::now_ms(), hours))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcmon_core::{CpuSample, GpuSample, MemorySample};

    const DAY: u64 = 20_000;

    fn reading(at_ms: u64, celsius: f64, card: &str) -> Snapshot {
        Snapshot {
            timestamp_ms: at_ms,
            cpu: CpuSample {
                usage_pct: Some(20.0),
                ..CpuSample::default()
            },
            memory: MemorySample {
                total_bytes: 16,
                used_bytes: 4,
                available_bytes: 12,
            },
            gpus: vec![GpuSample {
                id: card.into(),
                temperature_c: Some(celsius),
                temperature_max_c: Some(87.0),
                ..GpuSample::default()
            }],
            disks: Vec::new(),
            networks: Vec::new(),
            board: Default::default(),
            fps_state: Default::default(),
            fps: None,
        }
    }

    fn lines(history: &History, now_ms: u64, hours: u64) -> Vec<String> {
        let text = String::from_utf8(history.read(now_ms, hours)).unwrap();
        let full = text.lines().filter(|line| !line.is_empty());
        full.map(str::to_owned).collect()
    }

    #[test]
    fn a_minute_becomes_one_line_and_old_days_go_away() {
        let folder =
            std::env::temp_dir().join(format!("coolhead-historico-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        for name in ["19900.txt", "19980.txt", "notas.txt"] {
            fs::write(folder.join(name), "{\"cortada").unwrap();
        }
        let start = DAY * DAY_MS;
        let history = History::new(folder.clone());
        history.add(&reading(start, 60.0, "a"));
        history.add(&reading(start + 1_000, 61.0, "a"));
        let first =
            format!("[{start},[60.5,60.0,61.0],null,null,[20.0,20.0,20.0],[25.0,25.0,25.0]]");
        let parts = r#"{"gpu":"a","cpu_max":null,"gpu_max":87.0}"#;
        // O minuto de agora já aparece, sem estar no disco.
        assert_eq!(lines(&history, start, 1), [parts, first.as_str()]);
        assert!(!folder.join("20000.txt").exists());

        history.add(&reading(start + MINUTE_MS, 70.0, "a"));
        history.close();
        let saved = lines(&history, start + MINUTE_MS, 1);
        assert_eq!(saved.len(), 3, "{saved:?}");
        assert_eq!(saved[..2], [parts, first.as_str()]);
        assert!(!folder.join("19900.txt").exists());
        assert!(folder.join("19980.txt").exists() && folder.join("notas.txt").exists());

        // Outra placa e outro dia ganham a própria linha de peças.
        history.add(&reading(start + 2 * MINUTE_MS, 50.0, "b"));
        history.add(&reading(start + DAY_MS, 50.0, "b"));
        history.close();
        assert_eq!(lines(&history, start + DAY_MS, 24).len(), 7);
        assert_eq!(lines(&history, start + 2 * DAY_MS, 1).len(), 2);
        fs::remove_dir_all(folder).unwrap();
    }
}
