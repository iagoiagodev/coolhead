//! O que o overlay mostra. O jogo e a prévia do aplicativo usam a mesma conta.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::FrameStats;

const GB: f64 = (1u64 << 30) as f64;
const MISSING: &str = "—";
/// Por quanto tempo o aviso "Zerado" fica no jogo.
const NOTE_TIME: Duration = Duration::from_secs(2);
/// Abaixo disto um jogo claro passa pelo fundo e o overlay parece cinza.
const MIN_OPACITY_PCT: u8 = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelStyle {
    Line,
    #[default]
    Compact,
    /// Sem fundo.
    Text,
    Full,
    Bar,
}

/// O que a Linha e o Só números mostram de fábrica. O Compacto também era assim.
const BASE: [Metric; 6] = [
    Metric::Fps,
    Metric::Average,
    Metric::Low1,
    Metric::Low01,
    Metric::CpuTemperature,
    Metric::GpuTemperature,
];

impl PanelStyle {
    pub const ALL: [Self; 5] = [Self::Line, Self::Compact, Self::Text, Self::Full, Self::Bar];

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    fn metrics(self) -> Vec<Metric> {
        use Metric::*;
        match self {
            Self::Line | Self::Text => BASE.to_vec(),
            Self::Compact => Metric::ALL
                .into_iter()
                .filter(|metric| !matches!(metric, CpuClock | CpuPower | GpuClock | GpuPower))
                .collect(),
            Self::Full | Self::Bar => Metric::ALL.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    #[default]
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Fps,
    Average,
    #[serde(rename = "low_1")]
    Low1,
    #[serde(rename = "low_01")]
    Low01,
    /// Tempo por quadro e o gráfico dele.
    FrameTime,
    CpuTemperature,
    CpuUsage,
    CpuClock,
    CpuPower,
    GpuTemperature,
    GpuUsage,
    GpuClock,
    GpuPower,
    Vram,
    Memory,
}

impl Metric {
    pub const ALL: [Self; 15] = [
        Self::Fps,
        Self::Average,
        Self::Low1,
        Self::Low01,
        Self::FrameTime,
        Self::CpuTemperature,
        Self::CpuUsage,
        Self::CpuClock,
        Self::CpuPower,
        Self::GpuTemperature,
        Self::GpuUsage,
        Self::GpuClock,
        Self::GpuPower,
        Self::Vram,
        Self::Memory,
    ];
}

/// Escolhas da pessoa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
    pub style: PanelStyle,
    pub position: Position,
    pub scale_pct: u16,
    /// Só do fundo: o texto fica sempre inteiro.
    pub opacity_pct: u8,
    /// Cor do FPS e do gráfico, no formato `#rrggbb`.
    pub accent: String,
    /// Cada estilo guarda a sua lista.
    pub items: BTreeMap<PanelStyle, Vec<Metric>>,
    pub fahrenheit: bool,
    /// A Cunha no lugar da palavra FPS.
    pub mark: bool,
}

impl Default for PanelConfig {
    fn default() -> Self {
        Self {
            style: PanelStyle::default(),
            position: Position::default(),
            scale_pct: 100,
            opacity_pct: 86,
            accent: "#ff7f5c".into(),
            items: PanelStyle::ALL
                .into_iter()
                .map(|style| (style, style.metrics()))
                .collect(),
            fahrenheit: false,
            mark: false,
        }
    }
}

impl PanelConfig {
    /// Troca o que estiver fora do limite, venha da tela ou de um arquivo mexido à mão.
    pub fn normalized(mut self) -> Self {
        self.scale_pct = self.scale_pct.clamp(50, 200);
        self.opacity_pct = self.opacity_pct.clamp(MIN_OPACITY_PCT, 100);
        if rgb(&self.accent).is_none() {
            self.accent = Self::default().accent;
        }
        for style in PanelStyle::ALL {
            let metrics = self.items.entry(style).or_insert_with(|| style.metrics());
            *metrics = Metric::ALL
                .into_iter()
                .filter(|metric| metrics.contains(metric))
                .collect();
        }
        self
    }

    /// Quem nunca mexeu nos itens do Compacto ganha os novos. Uma lista escolhida fica como está.
    /// Chamar uma vez só, senão religa o que a pessoa desligar depois.
    pub fn renew_compact(&mut self) {
        if let Some(metrics) = self.items.get_mut(&PanelStyle::Compact)
            && *metrics == BASE
        {
            *metrics = PanelStyle::Compact.metrics();
        }
    }

    fn shows(&self, metric: Metric) -> bool {
        self.items
            .get(&self.style)
            .is_some_and(|metrics| metrics.contains(&metric))
    }

    /// Fundo que o estilo realmente usa.
    pub fn background_pct(&self) -> u8 {
        if self.style == PanelStyle::Text {
            0
        } else {
            self.opacity_pct
        }
    }
}

pub fn rgb(color: &str) -> Option<[u8; 3]> {
    let digits = color.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// Sensor sem leitura é `None`, nunca zero.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PartReadings {
    pub temperature_c: Option<f64>,
    /// Limite informado pela própria peça.
    pub temperature_max_c: Option<f64>,
    pub usage_pct: Option<f64>,
    pub clock_mhz: Option<f64>,
    pub power_w: Option<f64>,
}

impl PartReadings {
    /// Chegou ao limite dela.
    pub fn is_hot(&self) -> bool {
        self.temperature_c
            .zip(self.temperature_max_c)
            .is_some_and(|(now, limit)| now.round() >= limit)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryReadings {
    pub used_bytes: Option<f64>,
    pub total_bytes: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Readings {
    pub cpu: PartReadings,
    pub gpu: PartReadings,
    pub vram: MemoryReadings,
    pub memory: MemoryReadings,
}

/// Recado curto do Coolhead, como "Gravando 2:14".
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Notice {
    pub text: String,
    /// Com a Cunha mordendo ao lado enquanto grava.
    pub recording: bool,
}

/// Tudo o que o Coolhead manda para o jogo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelState {
    pub config: PanelConfig,
    pub readings: Readings,
    pub visible: bool,
    /// Quando muda, as contas do FPS recomeçam.
    pub reset: u32,
    pub notice: Option<Notice>,
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            config: PanelConfig::default(),
            readings: Readings::default(),
            visible: true,
            reset: 0,
            notice: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AverageView {
    pub label: &'static str,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartView {
    pub label: &'static str,
    pub temperature: Option<String>,
    /// Chegou ao limite dela.
    pub hot: bool,
    pub usage: Option<String>,
    pub clock: Option<String>,
    pub power: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MemoryView {
    pub label: &'static str,
    pub value: String,
    /// De 0 a 1.
    pub used: Option<f64>,
}

/// Textos prontos. `None` e listas vazias são o que a pessoa escolheu não ver.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct View {
    pub style: PanelStyle,
    /// Sem fundo, ou com fundo fraco, as letras ganham contorno escuro.
    pub outline: bool,
    pub fahrenheit: bool,
    pub fps: Option<String>,
    pub frame_time: Option<String>,
    pub averages: Vec<AverageView>,
    pub parts: Vec<PartView>,
    pub memories: Vec<MemoryView>,
    pub note: Option<Note>,
    /// A Cunha entra no lugar da palavra FPS.
    pub mark: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    pub text: String,
    pub recording: bool,
    /// Menos importante: em cor fraca.
    pub quiet: bool,
}

/// `since_reset` é há quanto tempo a pessoa zerou as contas.
pub fn view(
    config: &PanelConfig,
    readings: &Readings,
    stats: &FrameStats,
    since_reset: Option<Duration>,
    notice: Option<&Notice>,
) -> View {
    use Metric::*;
    let average = |metric, label, value: Option<f64>| {
        config.shows(metric).then(|| AverageView {
            label,
            value: number(value, 0, ""),
        })
    };
    let part = |label, readings: &PartReadings, metrics: [Metric; 4]| {
        let [temperature, usage, clock, power] = metrics.map(|metric| config.shows(metric));
        if ![temperature, usage, clock, power].contains(&true) {
            return None;
        }
        Some(PartView {
            label,
            hot: temperature && readings.is_hot(),
            temperature: temperature.then(|| {
                if config.fahrenheit {
                    let fahrenheit = readings.temperature_c.map(|celsius| celsius * 1.8 + 32.0);
                    number(fahrenheit, 0, "°F")
                } else {
                    number(readings.temperature_c, 0, "°")
                }
            }),
            usage: usage.then(|| number(readings.usage_pct, 0, "%")),
            clock: clock.then(|| number(readings.clock_mhz.map(|mhz| mhz / 1_000.0), 1, " GHz")),
            power: power.then(|| number(readings.power_w, 0, " W")),
        })
    };
    let memory = |metric, label, readings: &MemoryReadings| {
        config.shows(metric).then(|| {
            let used = readings.used_bytes.map(|bytes| bytes / GB);
            let total = readings.total_bytes.map(|bytes| bytes / GB);
            let in_line = matches!(config.style, PanelStyle::Line | PanelStyle::Bar);
            MemoryView {
                label,
                value: match total.filter(|_| used.is_some() && !in_line) {
                    Some(total) => format!("{} / {total:.0} GB", number(used, 1, "")),
                    None => number(used, 1, " GB"),
                },
                used: used
                    .zip(total.filter(|total| *total > 0.0))
                    .map(|(used, total)| (used / total).clamp(0.0, 1.0)),
            }
        })
    };
    View {
        style: config.style,
        outline: config.style == PanelStyle::Text,
        fahrenheit: config.fahrenheit,
        fps: config.shows(Fps).then(|| number(stats.fps(), 0, "")),
        frame_time: config
            .shows(FrameTime)
            .then(|| number(stats.fps().map(|fps| 1_000.0 / fps), 1, " ms")),
        averages: [
            average(Average, "Média", stats.average()),
            average(Low1, "1% low", stats.low_1()),
            average(Low01, "0,1% low", stats.low_01()),
        ]
        .into_iter()
        .flatten()
        .collect(),
        parts: [
            part(
                "CPU",
                &readings.cpu,
                [CpuTemperature, CpuUsage, CpuClock, CpuPower],
            ),
            part(
                "GPU",
                &readings.gpu,
                [GpuTemperature, GpuUsage, GpuClock, GpuPower],
            ),
        ]
        .into_iter()
        .flatten()
        .collect(),
        memories: [
            memory(Vram, "VRAM", &readings.vram),
            memory(Memory, "RAM", &readings.memory),
        ]
        .into_iter()
        .flatten()
        .collect(),
        note: since_reset
            .filter(|time| *time < NOTE_TIME)
            .map(|_| Note {
                text: "Zerado".into(),
                recording: false,
                quiet: true,
            })
            .or_else(|| {
                notice.map(|notice| Note {
                    text: notice.text.clone(),
                    recording: notice.recording,
                    quiet: false,
                })
            }),
        mark: config.mark,
    }
}

fn number(value: Option<f64>, decimals: usize, unit: &str) -> String {
    value.filter(|value| value.is_finite()).map_or_else(
        || MISSING.to_owned(),
        |value| format!("{value:.decimals$}{unit}").replace('.', ","),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(part: &PartView) -> String {
        [
            Some(part.label.to_owned()),
            part.temperature.clone(),
            part.usage.clone(),
            part.clock.clone(),
            part.power.clone(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
    }

    #[test]
    fn every_style_has_the_base_numbers() {
        let mut stats = FrameStats::default();
        (0..100).for_each(|_| stats.add(8.0));
        let readings = Readings {
            gpu: PartReadings {
                temperature_c: Some(86.6),
                temperature_max_c: Some(87.0),
                usage_pct: Some(94.0),
                clock_mhz: Some(2_655.0),
                power_w: Some(212.4),
            },
            memory: MemoryReadings {
                used_bytes: Some(22.7 * GB),
                total_bytes: Some(31.9 * GB),
            },
            ..Default::default()
        };
        let mut config = PanelConfig::default();
        for style in PanelStyle::ALL {
            config.style = style;
            let view = view(&config, &readings, &stats, None, None);
            assert_eq!(view.fps.as_deref(), Some("125"));
            let averages: Vec<_> = view.averages.iter().map(|a| a.value.as_str()).collect();
            assert_eq!(averages, ["125", "125", "—"]);
            assert_eq!(view.outline, style == PanelStyle::Text);
            assert_eq!(view.parts[1].temperature.as_deref(), Some("87°"));
            // O limite do processador é desconhecido: não avisa.
            assert_eq!([view.parts[0].hot, view.parts[1].hot], [false, true]);
        }

        config.style = PanelStyle::Full;
        config.fahrenheit = true;
        let notice = Notice {
            text: "Gravando 2:14".into(),
            recording: true,
        };
        let after = |seconds| Some(Duration::from_secs(seconds));
        let full = view(&config, &readings, &stats, after(1), Some(&notice));
        assert_eq!(full.frame_time.as_deref(), Some("8,0 ms"));
        assert_eq!(part(&full.parts[0]), "CPU — — — —");
        assert_eq!(part(&full.parts[1]), "GPU 188°F 94% 2,7 GHz 212 W");
        assert_eq!(full.memories[0].value, "—");
        assert_eq!(full.memories[1].value, "22,7 / 32 GB");
        assert!(!full.outline);
        assert_eq!(full.note.map(|note| note.text).as_deref(), Some("Zerado"));
        config.style = PanelStyle::Bar;
        let bar = view(&config, &readings, &stats, after(2), Some(&notice));
        assert_eq!(bar.memories[1].value, "22,7 GB");
        assert!(bar.note.is_some_and(|note| note.recording && !note.quiet));
    }

    #[test]
    fn only_the_untouched_compact_list_is_renewed() {
        let mut config = PanelConfig::default();
        let new = config.items[&PanelStyle::Compact].clone();
        assert!(new.contains(&Metric::Memory) && !new.contains(&Metric::CpuPower));
        config.items.insert(PanelStyle::Compact, BASE.to_vec());
        config.renew_compact();
        assert_eq!(config.items[&PanelStyle::Compact], new);
        assert_eq!(config.items[&PanelStyle::Line], BASE);

        let chosen = vec![Metric::Fps, Metric::CpuTemperature];
        config.items.insert(PanelStyle::Compact, chosen.clone());
        config.renew_compact();
        assert_eq!(config.items[&PanelStyle::Compact], chosen);
    }

    #[test]
    fn bad_settings_are_fixed() {
        let config: PanelConfig = serde_json::from_str(
            r##"{"scale_pct":9,"opacity_pct":40,"accent":"#12","items":{"line":["memory","fps","fps"]}}"##,
        )
        .unwrap();
        let config = config.normalized();
        let default = PanelConfig::default();
        assert_eq!(config.scale_pct, 50);
        assert_eq!(config.opacity_pct, 80);
        assert!(!config.fahrenheit);
        assert_eq!(config.accent, default.accent);
        assert_eq!(
            config.items[&PanelStyle::Line],
            [Metric::Fps, Metric::Memory]
        );
        assert_eq!(
            config.items[&PanelStyle::Full],
            default.items[&PanelStyle::Full]
        );
        assert_eq!(rgb("#ABCDEF"), Some([0xAB, 0xCD, 0xEF]));
        assert_eq!(rgb("#+12345"), None);
    }

    #[test]
    fn the_key_goes_through_every_style() {
        let mut style = PanelStyle::default();
        for _ in PanelStyle::ALL {
            style = style.next();
        }
        assert_eq!(style, PanelStyle::default());
    }
}
