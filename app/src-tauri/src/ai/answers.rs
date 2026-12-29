//! O que a IA recebe. Cada campo é escolhido aqui, um por um: nada do que o Coolhead lê passa
//! direto. Número de série, caminho de arquivo, nome do usuário e nome do PC nunca saem.

use std::collections::VecDeque;

use pcmon_bench::{Outcome, Part, Score};
use pcmon_core::{
    AppKind, AppSample, BoardReading, BoardSample, BoardState, CpuDriverState, DiskHealthState,
    GpuSample, GpuSource, GpuVendor, Range, Snapshot, SystemInfo,
};
use serde_json::{Value, json};

/// Uma leitura por segundo: dez minutos.
const HISTORY: usize = 600;
const RESULTS: usize = 30;
const GB: f64 = 1024.0 * 1024.0 * 1024.0;
const HIDDEN: &str = "(oculto)";
const NO_READING: &str = "Sem leitura deste sensor agora.";

/// Troca por "(oculto)" qualquer texto que mostre quem usa o PC.
pub struct Privacy {
    names: Vec<String>,
}

impl Privacy {
    pub fn of_user() -> Self {
        let folder = std::env::var("USERPROFILE").unwrap_or_default();
        let folder = folder.rsplit('\\').next().unwrap_or_default().to_owned();
        Self::new([
            std::env::var("USERNAME").unwrap_or_default(),
            std::env::var("COMPUTERNAME").unwrap_or_default(),
            folder,
        ])
    }

    fn new(names: impl IntoIterator<Item = String>) -> Self {
        Self {
            names: names
                .into_iter()
                .map(|name| name.trim().to_lowercase())
                .filter(|name| !name.is_empty())
                .collect(),
        }
    }

    pub fn safe(&self, text: &str) -> String {
        let lower = text.to_lowercase();
        let named = self.names.iter().any(|name| {
            // Um nome curto, como "Ana", só conta como palavra inteira.
            if name.chars().count() >= 4 {
                lower.contains(name)
            } else {
                lower
                    .split(|letter: char| !letter.is_alphanumeric())
                    .any(|word| word == name)
            }
        });
        let path = text.contains('\\') || text.contains(":/") || text.contains('@');
        if named || path {
            return HIDDEN.into();
        }
        text.chars().filter(|c| !c.is_control()).take(120).collect()
    }

    fn maybe(&self, text: Option<&String>) -> Option<String> {
        text.map(|text| self.safe(text))
    }
}

#[derive(Clone, Copy)]
struct Point {
    cpu: [Option<f64>; 2],
    gpu: [Option<f64>; 2],
}

/// As últimas leituras, para dizer a média e o máximo.
#[derive(Default)]
pub struct Readings {
    last: Option<Snapshot>,
    points: VecDeque<Point>,
    /// De qual placa são os pontos.
    gpu: Option<String>,
}

impl Readings {
    /// `None` quando os sensores pararam.
    pub fn add(&mut self, snapshot: Option<&Snapshot>) {
        self.last = snapshot.cloned();
        let Some(snapshot) = snapshot else {
            self.points.clear();
            return;
        };
        let gpu = snapshot.gpus.first();
        // Trocou a placa principal: o que já foi lido é da outra.
        if self.gpu.as_ref() != gpu.map(|gpu| &gpu.id) {
            self.gpu = gpu.map(|gpu| gpu.id.clone());
            for point in &mut self.points {
                point.gpu = [None; 2];
            }
        }
        self.points.push_back(Point {
            cpu: [snapshot.cpu.temperature_c, snapshot.cpu.usage_pct],
            gpu: [
                gpu.and_then(|gpu| gpu.temperature_c),
                gpu.and_then(|gpu| gpu.usage_pct),
            ],
        });
        if self.points.len() > HISTORY {
            self.points.pop_front();
        }
    }

    fn recent(&self, pick: impl Fn(&Point) -> Option<f64>) -> Value {
        let values: Vec<f64> = self.points.iter().filter_map(pick).collect();
        if values.is_empty() {
            return Value::Null;
        }
        let max = values.iter().copied().fold(f64::MIN, f64::max);
        let average = values.iter().sum::<f64>() / values.len() as f64;
        json!({ "media": round(average), "maximo": round(max) })
    }

    pub fn sensors(&self, privacy: &Privacy) -> Option<String> {
        let snapshot = self.last.as_ref()?;
        let cpu = &snapshot.cpu;
        let mut processor = json!({
            "temperatura_c": number(cpu.temperature_c),
            "temperatura_limite_c": number(cpu.temperature_max_c),
            "uso_pct": number(cpu.usage_pct),
            "clock_mhz": number(cpu.clock_mhz),
            "consumo_w": number(cpu.power_w),
            "ultimos_minutos": {
                "temperatura_c": self.recent(|point| point.cpu[0]),
                "uso_pct": self.recent(|point| point.cpu[1]),
            },
        });
        if cpu.temperature_c.is_none() {
            processor["sem_temperatura_porque"] = match cpu.driver {
                CpuDriverState::NotInstalled => {
                    "Falta instalar o PawnIO, que o Coolhead usa para ler esta temperatura."
                }
                CpuDriverState::NeedsService => {
                    "Falta ligar a leitura pelo aplicativo do Coolhead."
                }
                CpuDriverState::UnsupportedCpu => {
                    "O Coolhead ainda não lê a temperatura deste modelo."
                }
                CpuDriverState::Ready | CpuDriverState::Failed => NO_READING,
            }
            .into();
        }
        let gpus: Vec<Value> = snapshot
            .gpus
            .iter()
            .enumerate()
            .map(|(index, gpu)| {
                let mut card = json!({
                    "modelo": privacy.safe(&gpu.name),
                    "temperatura_c": number(gpu.temperature_c),
                    "temperatura_limite_c": number(gpu.temperature_max_c),
                    "uso_pct": number(gpu.usage_pct),
                    "clock_mhz": number(gpu.core_clock_mhz),
                    "memoria_usada_gb": gigabytes(gpu.vram_used_bytes),
                    "memoria_total_gb": gigabytes(gpu.vram_total_bytes),
                    "ventoinha_pct": number(gpu.fan_pct),
                    "ventoinha_rpm": number(gpu.fan_rpm),
                    "principal": index == 0,
                    "integrada_ao_processador": gpu.integrated,
                    "consumo_w": number(gpu.power_w),
                    "consumo_limite_w": number(gpu.power_limit_w),
                });
                if gpu.temperature_c.is_none() {
                    card["sem_temperatura_porque"] = no_gpu_temperature(gpu).into();
                }
                if index == 0 {
                    card["ultimos_minutos"] = json!({
                        "temperatura_c": self.recent(|point| point.gpu[0]),
                        "uso_pct": self.recent(|point| point.gpu[1]),
                    });
                }
                card
            })
            .collect();
        let disks: Vec<Value> = snapshot
            .disks
            .iter()
            .map(|disk| {
                let health = disk.health.as_ref();
                let mut answer = json!({
                    "disco": privacy.safe(&disk.name),
                    "uso_pct": number(disk.active_pct),
                    "leitura_mb_s": number(disk.read_bytes_per_s.map(|bytes| bytes / 1e6)),
                    "gravacao_mb_s": number(disk.write_bytes_per_s.map(|bytes| bytes / 1e6)),
                    "temperatura_c": number(health.and_then(|disk| disk.temperature_c)),
                    "vida_usada_pct": number(health.and_then(|disk| disk.used_pct)),
                    "reserva_pct": number(health.and_then(|disk| disk.spare_pct)),
                    "horas_ligado": health.and_then(|disk| disk.power_on_hours),
                    "total_gravado_tb": number(
                        health
                            .and_then(|disk| disk.written_bytes)
                            .map(|bytes| bytes as f64 / 1e12),
                    ),
                    "avisou_que_pode_falhar": health.and_then(|disk| disk.failing),
                });
                if health.is_none_or(|disk| disk.temperature_c.is_none()) {
                    let state = health.map(|disk| disk.state);
                    answer["sem_temperatura_porque"] = no_disk_reading(state).into();
                }
                answer
            })
            .collect();
        let memory = &snapshot.memory;
        let game = snapshot.fps.as_ref().map(|fps| {
            json!({
                "programa": privacy.safe(&fps.app),
                "fps": round(fps.fps),
                "fps_1pct_mais_lento": number(fps.low_1pct_fps),
            })
        });
        Some(text(&json!({
            "processador": processor,
            "placas_de_video": gpus,
            "memoria": {
                "usada_gb": gigabytes(Some(memory.used_bytes)),
                "total_gb": gigabytes(Some(memory.total_bytes)),
            },
            "placa_mae": board(&snapshot.board, privacy),
            "discos": disks,
            "fps": game,
            "ultimos_minutos_cobrem_segundos": self.points.len(),
        })))
    }
}

fn board(board: &BoardSample, privacy: &Privacy) -> Value {
    let list = |readings: &[BoardReading], digits: i32| -> Vec<Value> {
        let scale = 10f64.powi(digits);
        readings
            .iter()
            .map(|reading| {
                json!({
                    "nome": privacy.safe(&reading.name),
                    "valor": reading.value.map(|value| (value * scale).round() / scale),
                })
            })
            .collect()
    };
    let mut answer = json!({
        "chip_de_sensores": privacy.maybe(board.chip.as_ref()),
        "temperaturas_c": list(&board.temperatures, 1),
        "ventoinhas_rpm": list(&board.fans, 0),
        "tensoes_v": list(&board.voltages, 2),
        "observacao": "Os nomes são genéricos: o chip não diz o que está ligado em cada entrada, e uma \
                       entrada vazia pode mostrar uma temperatura sem sentido.",
    });
    if board.state != BoardState::Ready {
        answer["sem_leitura_porque"] = match board.state {
            BoardState::NotInstalled => {
                "Falta instalar o PawnIO, que o Coolhead usa para ler a placa-mãe."
            }
            BoardState::NeedsService => "Falta ligar a leitura pelo aplicativo do Coolhead.",
            BoardState::Portable => "O Coolhead não lê a placa-mãe de notebooks.",
            BoardState::UnknownChip => {
                "O Coolhead não reconheceu o chip de sensores desta placa-mãe."
            }
            BoardState::Locked => {
                "A placa-mãe bloqueia o chip de sensores, e o Coolhead não desbloqueia."
            }
            BoardState::Ready | BoardState::Failed => NO_READING,
        }
        .into();
    }
    answer
}

fn no_disk_reading(state: Option<DiskHealthState>) -> &'static str {
    match state {
        Some(DiskHealthState::NeedsService) => "Falta ligar a leitura pelo aplicativo do Coolhead.",
        Some(DiskHealthState::Ready | DiskHealthState::NotReported) => "Este disco não informa.",
        Some(DiskHealthState::Asleep) => "O disco está dormindo para poupar energia.",
        Some(DiskHealthState::Failed) | None => NO_READING,
    }
}

fn no_gpu_temperature(gpu: &GpuSample) -> &'static str {
    match (gpu.source, gpu.vendor) {
        (GpuSource::Driver, _) => NO_READING,
        (GpuSource::Windows, GpuVendor::Other) => {
            "O Coolhead não lê a temperatura de placas deste fabricante."
        }
        (GpuSource::Windows, _) => {
            "O driver do fabricante não respondeu. Só o Windows informou o uso."
        }
    }
}

pub fn parts(info: &SystemInfo, privacy: &Privacy) -> String {
    let board = info.board.as_ref();
    let memory: Vec<Value> = info
        .memory_modules
        .iter()
        .map(|module| {
            json!({
                "fabricante": privacy.maybe(module.manufacturer.as_ref()),
                "modelo": privacy.maybe(module.part_number.as_ref()),
                "tamanho_gb": gigabytes(module.capacity_bytes),
                "velocidade_mt_s": module.configured_speed,
            })
        })
        .collect();
    let gpus: Vec<Value> = info
        .gpus
        .iter()
        .map(|gpu| {
            json!({
                "modelo": privacy.maybe(gpu.name.as_ref()),
                "driver": privacy.maybe(gpu.driver.as_ref()),
                "memoria_gb": gigabytes(gpu.vram_bytes),
            })
        })
        .collect();
    let disks: Vec<Value> = info
        .disks
        .iter()
        .map(|disk| {
            json!({
                "modelo": privacy.maybe(disk.model.as_ref()),
                "tamanho_gb": disk.size_bytes.map(|bytes| (bytes as f64 / 1e9).round()),
                "ligacao": privacy.maybe(disk.bus.as_ref()),
                "tipo": privacy.maybe(disk.kind.as_ref()),
            })
        })
        .collect();
    text(&json!({
        "windows": privacy.maybe(info.os.as_ref()),
        "processador": {
            "modelo": privacy.maybe(info.cpu.name.as_ref()),
            "nucleos": info.cpu.cores,
            "threads": info.cpu.threads,
            "clock_base_mhz": info.cpu.base_clock_mhz,
        },
        "placas_de_video": gpus,
        "memoria": memory,
        "discos": disks,
        "placa_mae": {
            "fabricante": privacy.maybe(board.and_then(|board| board.manufacturer.as_ref())),
            "modelo": privacy.maybe(board.and_then(|board| board.product.as_ref())),
            "bios": privacy.maybe(info.bios.as_ref().and_then(|bios| bios.version.as_ref())),
        },
        "observacao": "Valor nulo quer dizer que o Windows não informou.",
    }))
}

pub fn programs(apps: &[AppSample], privacy: &Privacy) -> String {
    let apps: Vec<Value> = apps
        .iter()
        .map(|app| {
            json!({
                "nome": privacy.safe(&app.name),
                "tipo": match app.kind {
                    AppKind::Game => "jogo",
                    AppKind::MaybeGame => "talvez jogo",
                    AppKind::App => "programa",
                },
                "em_uso_agora": app.focused,
                "minimizado": app.minimized,
                "processador_pct": number(app.cpu_pct),
                "placa_de_video_pct": number(app.gpu_pct),
                "memoria_mb": app.memory_bytes.map(|bytes| bytes / (1024 * 1024)),
            })
        })
        .collect();
    text(&json!({ "programas_com_janela": apps }))
}

pub fn part_name(part: Part) -> &'static str {
    match part {
        Part::Cpu => "processador",
        Part::Gpu => "placa de vídeo",
        Part::Memory => "memória",
        Part::Disk => "disco",
    }
}

pub fn results(outcomes: &[Outcome], now_ms: u64, privacy: &Privacy) -> String {
    let list: Vec<Value> = outcomes
        .iter()
        .take(RESULTS)
        .map(|outcome| {
            let mut result = match &outcome.score {
                Score::Cpu {
                    all_points,
                    one_points,
                } => json!({
                    "pontos_todos_os_nucleos": round(*all_points),
                    "pontos_um_nucleo": round(*one_points),
                }),
                Score::Gpu {
                    points,
                    average_fps,
                    low_1pct_fps,
                } => json!({
                    "pontos": round(*points),
                    "fps_medio": round(*average_fps),
                    "fps_1pct_mais_lento": number(*low_1pct_fps),
                }),
                Score::Memory {
                    read_gb_s,
                    latency_ns,
                } => json!({
                    "leitura_gb_s": round(*read_gb_s),
                    "atraso_ns": round(*latency_ns),
                }),
                Score::Disk {
                    read_mb_s,
                    write_mb_s,
                } => json!({
                    "leitura_mb_s": round(*read_mb_s),
                    "gravacao_mb_s": round(*write_mb_s),
                }),
            };
            result["peca"] = part_name(outcome.score.part()).into();
            result["quando"] = ago(now_ms.saturating_sub(outcome.id)).into();
            result["versao_do_teste"] = outcome.version.into();
            result["temperatura_c"] = range(outcome.temperature_c);
            result["clock_mhz"] = range(outcome.clock_mhz);
            result["consumo_w"] = range(outcome.power_w);
            if !outcome.note.is_empty() {
                result["anotacao_da_pessoa"] = privacy.safe(&outcome.note).into();
            }
            result
        })
        .collect();
    text(&json!({ "testes": list, "total_salvo": outcomes.len() }))
}

pub fn ago(ms: u64) -> String {
    let minutes = ms / 60_000;
    let (count, one, many) = match minutes {
        0 => return "agora há pouco".into(),
        1..60 => (minutes, "minuto", "minutos"),
        60..1440 => (minutes / 60, "hora", "horas"),
        _ => (minutes / 1440, "dia", "dias"),
    };
    format!("há {count} {}", if count == 1 { one } else { many })
}

fn text(value: &Value) -> String {
    // Escrever um `Value` em texto não falha.
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn round(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn number(value: Option<f64>) -> Option<f64> {
    value.map(round)
}

fn gigabytes(bytes: Option<u64>) -> Option<f64> {
    bytes.map(|bytes| round(bytes as f64 / GB))
}

fn range(range: Option<Range>) -> Value {
    range.map_or(
        Value::Null,
        |range| json!({ "media": round(range.average), "maximo": round(range.max) }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcmon_core::{BoardInfo, CpuInfo, CpuSample, DiskInfo, GpuInfo, NetworkSample};

    fn privacy() -> Privacy {
        Privacy::new(["Fulano".into(), "PC-DA-SALA".into(), "ana".into()])
    }

    #[test]
    fn nothing_personal_goes_out() {
        let privacy = privacy();
        for text in [
            r"C:\Users\x\jogo.exe",
            r"\\servidor\pasta",
            "Editor do fulano",
            "pc-da-sala",
            "Fotos da Ana",
            "alguem@exemplo.com",
        ] {
            assert_eq!(privacy.safe(text), HIDDEN, "{text}");
        }
        assert_eq!(privacy.safe("Banana 2"), "Banana 2");

        let apps = [AppSample {
            name: "Jogo".into(),
            path: Some(r"C:\Users\Fulano\segredo\jogo.exe".into()),
            kind: AppKind::Game,
            pid: 987_654,
            windows: 1,
            minimized: false,
            focused: true,
            cpu_pct: Some(1.25),
            memory_bytes: None,
            gpu_pct: None,
        }];
        let sent = programs(&apps, &privacy);
        assert!(sent.contains("Jogo"));
        assert!(!sent.contains("segredo") && !sent.contains("987654"));

        let info = SystemInfo {
            os: Some("Windows 11".into()),
            cpu: CpuInfo::default(),
            board: Some(BoardInfo {
                manufacturer: Some("Marca".into()),
                product: Some("Placa".into()),
                version: Some("versao-secreta".into()),
            }),
            gpus: vec![GpuInfo {
                name: Some("Placa".into()),
                vbios: Some("vbios-secreta".into()),
                ..Default::default()
            }],
            disks: vec![DiskInfo {
                number: Some(0),
                model: Some("Disco de Fulano".into()),
                size_bytes: Some(1_000_000_000_000),
                bus: None,
                kind: None,
            }],
            warnings: vec!["aviso-secreto".into()],
            ..Default::default()
        };
        let sent = parts(&info, &privacy);
        assert!(!sent.contains("secret") && !sent.contains("Fulano"));
        assert!(sent.contains("1000.0"));
    }

    #[test]
    fn changing_the_main_card_forgets_the_other_one() {
        let snapshot = |id: &str, celsius| Snapshot {
            timestamp_ms: 0,
            cpu: CpuSample::default(),
            memory: Default::default(),
            gpus: vec![GpuSample {
                id: id.into(),
                temperature_c: celsius,
                ..Default::default()
            }],
            disks: Vec::new(),
            networks: Vec::new(),
            board: Default::default(),
            fps_state: Default::default(),
            fps: None,
        };
        let mut readings = Readings::default();
        let first = |readings: &Readings| -> Value {
            let sent = readings.sensors(&privacy()).unwrap();
            serde_json::from_str::<Value>(&sent).unwrap()["placas_de_video"][0].clone()
        };
        readings.add(Some(&snapshot("a", Some(80.0))));
        readings.add(Some(&snapshot("b", Some(40.0))));
        assert_eq!(
            first(&readings)["ultimos_minutos"]["temperatura_c"]["maximo"],
            40.0
        );
        readings.add(Some(&snapshot("c", None)));
        let card = first(&readings);
        assert_eq!(card["temperatura_c"], Value::Null);
        assert_eq!(card["ultimos_minutos"]["temperatura_c"], Value::Null);
        assert!(card["sem_temperatura_porque"].is_string());
    }

    #[test]
    fn missing_sensor_is_never_zero() {
        let mut readings = Readings::default();
        assert_eq!(readings.sensors(&privacy()), None);
        let snapshot = Snapshot {
            timestamp_ms: 0,
            cpu: CpuSample {
                usage_pct: Some(10.0),
                driver: CpuDriverState::NeedsService,
                ..Default::default()
            },
            memory: Default::default(),
            gpus: Vec::new(),
            disks: Vec::new(),
            networks: vec![NetworkSample {
                name: "rede-secreta".into(),
                received_bytes_per_s: None,
                sent_bytes_per_s: None,
            }],
            board: BoardSample {
                state: BoardState::Ready,
                fans: vec![
                    BoardReading {
                        name: "Ventoinha 1".into(),
                        value: Some(0.0),
                    },
                    BoardReading {
                        name: "Ventoinha 2".into(),
                        value: None,
                    },
                ],
                ..Default::default()
            },
            fps_state: Default::default(),
            fps: None,
        };
        readings.add(Some(&snapshot));
        readings.add(Some(&Snapshot {
            cpu: CpuSample {
                usage_pct: Some(30.0),
                ..snapshot.cpu.clone()
            },
            ..snapshot
        }));
        let sent = readings.sensors(&privacy()).unwrap();
        assert!(!sent.contains("secreta"));
        let sent: Value = serde_json::from_str(&sent).unwrap();
        let cpu = &sent["processador"];
        assert_eq!(cpu["temperatura_c"], Value::Null);
        assert!(cpu["sem_temperatura_porque"].is_string());
        assert_eq!(cpu["ultimos_minutos"]["temperatura_c"], Value::Null);
        assert_eq!(cpu["ultimos_minutos"]["uso_pct"]["media"], 20.0);
        assert_eq!(cpu["ultimos_minutos"]["uso_pct"]["maximo"], 30.0);
        let fans = &sent["placa_mae"]["ventoinhas_rpm"];
        assert_eq!(fans[0]["valor"], 0.0);
        assert_eq!(fans[1]["valor"], Value::Null);
        readings.add(None);
        assert_eq!(readings.sensors(&privacy()), None);
    }

    #[test]
    fn time_is_relative() {
        assert_eq!(ago(1000), "agora há pouco");
        assert_eq!(ago(60_000), "há 1 minuto");
        assert_eq!(ago(5 * 3_600_000), "há 5 horas");
        assert_eq!(ago(49 * 3_600_000), "há 2 dias");
    }
}
