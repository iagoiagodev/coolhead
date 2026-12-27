//! Protótipo de terminal: mostra o que o núcleo consegue ler.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use pcmon_core::{Sampler, Snapshot, read_system_info};

const HELP: &str = "\
pcmon-cli info                 informações do PC, em JSON
pcmon-cli watch [opções]       sensores ao vivo
    --seconds N                para depois de N leituras (padrão: sem fim)
    --json                     uma leitura JSON por linha
    --csv ARQUIVO              grava também em CSV (não sobrescreve)";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("info") => {
            println!("{}", serde_json::to_string_pretty(&read_system_info())?);
            Ok(())
        }
        Some("watch") => watch(args),
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

fn watch(mut args: impl Iterator<Item = String>) -> Result<()> {
    let (mut limit, mut json, mut csv) = (None, false, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--seconds" => {
                limit = Some(
                    args.next()
                        .context("--seconds precisa de um número")?
                        .parse::<u64>()?,
                )
            }
            "--csv" => {
                let path = args.next().context("--csv precisa de um arquivo")?;
                let file = File::create_new(&path).with_context(|| format!("criar {path}"))?;
                let mut writer = BufWriter::new(file);
                writeln!(writer, "{CSV_HEADER}")?;
                csv = Some(writer);
            }
            other => bail!("opção desconhecida: {other}\n{HELP}"),
        }
    }

    let mut sampler = Sampler::new()?;
    let mut count = 0;
    while limit.is_none_or(|limit| count < limit) {
        std::thread::sleep(Duration::from_secs(1));
        let snapshot = sampler.sample()?;
        if json {
            println!("{}", serde_json::to_string(&snapshot)?);
        } else {
            println!("{}", line(&snapshot));
        }
        if let Some(writer) = &mut csv {
            writeln!(writer, "{}", csv_row(&snapshot))?;
            writer.flush()?;
        }
        count += 1;
    }
    Ok(())
}

fn show(value: Option<f64>, unit: &str) -> String {
    value.map_or_else(|| "sem leitura".into(), |v| format!("{v:.0}{unit}"))
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / 1024f64.powi(3)
}

fn line(s: &Snapshot) -> String {
    let mut text = format!(
        "CPU {} {} | RAM {:.1}/{:.1} GB",
        show(s.cpu.usage_pct, "%"),
        show(s.cpu.clock_mhz, " MHz"),
        gib(s.memory.used_bytes),
        gib(s.memory.total_bytes),
    );
    for g in &s.gpus {
        text += &format!(
            " | GPU {} {} {} consumo {} ventoinha {}",
            show(g.usage_pct, "%"),
            show(g.temperature_c, " °C"),
            show(g.core_clock_mhz, " MHz"),
            show(g.power_w, " W"),
            show(g.fan_pct, "%"),
        );
    }
    text
}

const CSV_HEADER: &str = "timestamp_ms,cpu_uso_pct,cpu_clock_mhz,ram_usada_bytes,\
gpu_uso_pct,gpu_temp_c,gpu_clock_mhz,gpu_consumo_w,gpu_vram_usada_bytes";

/// Sensor sem leitura vira campo vazio.
fn csv_row(s: &Snapshot) -> String {
    let number = |v: Option<f64>| v.map_or_else(String::new, |v| format!("{v:.1}"));
    let gpu = s.gpus.first();
    [
        s.timestamp_ms.to_string(),
        number(s.cpu.usage_pct),
        number(s.cpu.clock_mhz),
        s.memory.used_bytes.to_string(),
        number(gpu.and_then(|g| g.usage_pct)),
        number(gpu.and_then(|g| g.temperature_c)),
        number(gpu.and_then(|g| g.core_clock_mhz)),
        number(gpu.and_then(|g| g.power_w)),
        gpu.and_then(|g| g.vram_used_bytes)
            .map_or_else(String::new, |v| v.to_string()),
    ]
    .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcmon_core::{CpuSample, MemorySample};

    #[test]
    fn missing_sensor_is_an_empty_csv_field() {
        let snapshot = Snapshot {
            timestamp_ms: 5,
            cpu: CpuSample {
                usage_pct: Some(12.34),
                ..Default::default()
            },
            memory: MemorySample {
                used_bytes: 7,
                ..Default::default()
            },
            gpus: vec![],
            disks: vec![],
            networks: vec![],
        };
        let row = csv_row(&snapshot);
        assert_eq!(row, "5,12.3,,7,,,,,");
        assert_eq!(row.matches(',').count(), CSV_HEADER.matches(',').count());
    }
}
