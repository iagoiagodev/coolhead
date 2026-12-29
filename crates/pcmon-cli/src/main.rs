//! Protótipo de terminal: mostra o que o núcleo consegue ler.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use pcmon_bench::{Bench, BenchStore, Durations, Part, check_vram};
use pcmon_core::{
    AppsReader, CpuDriverState, FpsState, Game, Hotkeys, PcSetup, Sampler, SessionStore, Snapshot,
    compare, default_hotkeys, read_system_info,
};

const PRESENTMON: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../third_party/presentmon/PresentMon-2.6.1-x64.exe"
);

const HELP: &str = "\
pcmon-cli info                 informações do PC, em JSON
pcmon-cli watch [opções]       sensores ao vivo
    --seconds N                para depois de N leituras (padrão: sem fim)
    --json                     uma leitura JSON por linha
    --fps                      mede FPS (precisa de administrador)
    --csv ARQUIVO              grava também em CSV (não sobrescreve)
pcmon-cli apps [--all]         programas abertos; --all inclui os escondidos
pcmon-cli hotkeys              testa se os atalhos padrão estão livres
pcmon-cli record PASTA PID SEG grava os quadros de um programa (precisa de administrador)
pcmon-cli compare PASTA A B    compara duas gravações
pcmon-cli test PASTA [--curto] testa as peças no máximo e salva; --curto dura uns 10 s
pcmon-cli vram SEG             confere a memória da placa de vídeo; não muda nenhum ajuste";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("info") => {
            println!("{}", serde_json::to_string_pretty(&read_system_info())?);
            Ok(())
        }
        Some("watch") => watch(args),
        Some("apps") => apps(args.next().as_deref() == Some("--all")),
        Some("hotkeys") => {
            let states = Hotkeys::start(|_| {})?.set(default_hotkeys())?;
            for (action, state) in states {
                println!("{action:?}: {state:?}");
            }
            Ok(())
        }
        Some("record") => {
            let [folder, pid, seconds] = exactly(args)?;
            record(&folder, pid.parse()?, seconds.parse()?)
        }
        Some("compare") => {
            let [folder, before, after] = exactly(args)?;
            let store = SessionStore::open(folder)?;
            let load = |id: String| anyhow::Ok(store.load(id.parse()?)?.summary);
            let result = compare(&load(before)?, &load(after)?)?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(())
        }
        Some("test") => test(args),
        Some("vram") => {
            let [seconds] = exactly(args)?;
            let check = check_vram(None, Duration::from_secs(seconds.parse()?))?;
            println!(
                "{} MB, {} voltas, {} bits errados, leitura de {:.1} GB/s",
                check.tested_bytes / 1024 / 1024,
                check.passes,
                check.wrong_bits,
                check.read_gb_s
            );
            Ok(())
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

fn exactly<const N: usize>(args: impl Iterator<Item = String>) -> Result<[String; N]> {
    let args: Vec<_> = args.collect();
    args.try_into()
        .ok()
        .with_context(|| format!("faltam ou sobram opções\n{HELP}"))
}

fn apps(hidden: bool) -> Result<()> {
    let mut reader = AppsReader::new()?;
    std::thread::sleep(Duration::from_secs(1));
    for app in reader.sample(hidden)? {
        println!(
            "{:?} | {} | pid {} | {} janela(s) | CPU {} | {} | GPU {}",
            app.kind,
            app.name,
            app.pid,
            app.windows,
            show(app.cpu_pct, "%"),
            show(app.memory_bytes.map(|b| b as f64 / 1024f64.powi(2)), " MB"),
            show(app.gpu_pct, "%"),
        );
    }
    Ok(())
}

fn record(folder: &str, pid: u32, seconds: u64) -> Result<()> {
    let store = SessionStore::open(folder)?;
    let mut sampler = Sampler::new(Some(Path::new(PRESENTMON)))?;
    // Dá tempo de o PresentMon abrir ou recusar por falta de permissão.
    std::thread::sleep(Duration::from_secs(1));
    sampler.sample()?;
    let game = Game {
        name: format!("processo {pid}"),
        path: None,
    };
    sampler.start_recording(
        game,
        PcSetup::from(&read_system_info()),
        pid,
        Some(Duration::from_secs(seconds)),
    )?;
    let session = loop {
        std::thread::sleep(Duration::from_secs(1));
        sampler.sample()?;
        if let Some(finished) = sampler.take_finished() {
            break finished?;
        }
    };
    store.save(&session)?;
    println!("{}", serde_json::to_string_pretty(&session.summary)?);
    Ok(())
}

fn watch(mut args: impl Iterator<Item = String>) -> Result<()> {
    let (mut limit, mut json, mut fps, mut csv) = (None, false, false, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--fps" => fps = true,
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

    let mut sampler = Sampler::new(fps.then_some(Path::new(PRESENTMON)))?;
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
        "CPU {} {} {} consumo {} | RAM {:.1}/{:.1} GB",
        show(s.cpu.usage_pct, "%"),
        show(s.cpu.clock_mhz, " MHz"),
        show(s.cpu.temperature_c, " °C"),
        show(s.cpu.power_w, " W"),
        gib(s.memory.used_bytes),
        gib(s.memory.total_bytes),
    );
    for g in &s.gpus {
        text += &format!(
            " | {} {} {} {} consumo {} ventoinha {} {}",
            g.name,
            show(g.usage_pct, "%"),
            show(g.temperature_c, " °C"),
            show(g.core_clock_mhz, " MHz"),
            show(g.power_w, " W"),
            show(g.fan_pct, "%"),
            show(g.fan_rpm, " RPM"),
        );
    }
    if let Some(f) = &s.fps {
        text += &format!(
            " | {} {:.0} FPS, {:.1} ms, 1% baixo {}",
            f.app,
            f.fps,
            f.frame_time_ms,
            show(f.low_1pct_fps, " FPS"),
        );
    } else if s.fps_state != FpsState::Off {
        text += &format!(" | FPS: {:?}", s.fps_state);
    }
    if s.cpu.driver != CpuDriverState::Ready {
        text += &format!(" | driver da CPU: {:?}", s.cpu.driver);
    }
    let board = &s.board;
    text += &format!(
        " | placa-mãe: {:?} {}",
        board.state,
        board.chip.as_deref().unwrap_or("")
    );
    for (readings, unit) in [
        (&board.temperatures, " °C"),
        (&board.fans, " RPM"),
        (&board.voltages, " V"),
    ] {
        for reading in readings {
            let value = reading.value.map(|v| format!("{v:.2}{unit}"));
            text += &format!(
                ", {} {}",
                reading.name,
                value.as_deref().unwrap_or("sem leitura")
            );
        }
    }
    text
}

const CSV_HEADER: &str = "timestamp_ms,cpu_uso_pct,cpu_clock_mhz,ram_usada_bytes,\
gpu_uso_pct,gpu_temp_c,gpu_clock_mhz,gpu_consumo_w,gpu_vram_usada_bytes,\
cpu_temp_c,cpu_consumo_w,fps,tempo_quadro_ms,fps_1pct_baixo";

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
        number(s.cpu.temperature_c),
        number(s.cpu.power_w),
        number(s.fps.as_ref().map(|f| f.fps)),
        number(s.fps.as_ref().map(|f| f.frame_time_ms)),
        number(s.fps.as_ref().and_then(|f| f.low_1pct_fps)),
    ]
    .join(",")
}

fn test(mut args: impl Iterator<Item = String>) -> Result<()> {
    let folder = args.next().context("diga a pasta dos resultados")?;
    let short = Duration::from_secs(1);
    let durations = match args.next().as_deref() {
        Some("--curto") => Durations {
            one_core: short,
            all_cores: short,
            scene: short,
            latency: short,
            speed: short,
            disk: short,
        },
        None => Durations::default(),
        Some(other) => bail!("opção desconhecida: {other}"),
    };
    let store = BenchStore::open(&folder)?;
    let bench = Bench::new(store, std::path::absolute(folder)?, durations, || ());
    let mut sampler = Sampler::new(None)?;
    bench.start(&[Part::Cpu, Part::Gpu, Part::Memory, Part::Disk])?;
    while bench.is_running() {
        std::thread::sleep(Duration::from_secs(1));
        bench.add_snapshot(&sampler.sample()?);
    }
    println!("{}", serde_json::to_string(&bench.view().end)?);
    for outcome in bench.store().list()? {
        println!("{}", serde_json::to_string(&outcome)?);
    }
    Ok(())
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
            board: Default::default(),
            fps_state: FpsState::Off,
            fps: None,
        };
        let row = csv_row(&snapshot);
        assert_eq!(row, "5,12.3,,7,,,,,,,,,,");
        assert_eq!(row.matches(',').count(), CSV_HEADER.matches(',').count());
    }
}
