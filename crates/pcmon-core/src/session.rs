//! Gravação de uma sessão de jogo: quadros, sensores, resumo e comparação.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::fps::{Frame, slowest_fps};
use crate::library::key;
use crate::model::{Snapshot, SystemInfo};

/// Abaixo disso, 1% ou 0,1% seria um quadro só, ou nenhum.
const LOW_1PCT_MIN_FRAMES: usize = 100;
const LOW_01PCT_MIN_FRAMES: usize = 1000;
/// Limite de segurança para uma gravação esquecida ligada.
const MAX_DURATION: Duration = Duration::from_secs(2 * 60 * 60);
/// O PresentMon entrega os quadros com atraso; espera os últimos chegarem.
const SETTLE: Duration = Duration::from_millis(1_500);
/// Diferença menor que esta é "quase igual". Provisório: falta medir quanto o mesmo trecho de
/// jogo varia de uma gravação para outra.
const SAME_PCT: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionEnd {
    Stopped,
    TimeLimit,
    /// O jogo fechou antes: a gravação ficou incompleta.
    GameClosed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    #[serde(flatten)]
    pub summary: SessionSummary,
    /// Instante de cada quadro, em segundos desde o começo.
    pub frame_at_s: Vec<f32>,
    pub frame_ms: Vec<f32>,
    pub readings: Vec<SessionReading>,
    pub marks_s: Vec<f64>,
}

/// A parte leve da gravação, para as listas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    /// Começo da gravação, em ms desde 1970. Também identifica o arquivo.
    pub id: u64,
    pub game: Game,
    pub pc: PcSetup,
    #[serde(default)]
    pub note: String,
    pub duration_s: f64,
    pub end: SessionEnd,
    pub stats: SessionStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    pub path: Option<PathBuf>,
}

/// O que muda o desempenho e ajuda a explicar uma diferença entre gravações.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcSetup {
    pub os: Option<String>,
    pub cpu: Option<String>,
    pub gpu: Option<String>,
    pub gpu_driver: Option<String>,
    pub memory_bytes: Option<u64>,
    /// Do pente mais lento, em MT/s.
    pub memory_speed: Option<u32>,
}

impl From<&SystemInfo> for PcSetup {
    fn from(info: &SystemInfo) -> Self {
        let gpu = info.gpus.first();
        let modules = &info.memory_modules;
        Self {
            os: info.os.clone(),
            cpu: info.cpu.name.clone(),
            gpu: gpu.and_then(|gpu| gpu.name.clone()),
            gpu_driver: gpu.and_then(|gpu| gpu.driver.clone()),
            memory_bytes: modules
                .iter()
                .filter_map(|module| module.capacity_bytes)
                .reduce(|a, b| a + b),
            memory_speed: modules.iter().filter_map(|m| m.configured_speed).min(),
        }
    }
}

impl Game {
    pub fn is_same(&self, other: &Self) -> bool {
        match (&self.path, &other.path) {
            (Some(a), Some(b)) => key(a) == key(b),
            _ => self.name == other.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionStats {
    pub frames: usize,
    pub average_fps: f64,
    pub low_1pct_fps: Option<f64>,
    pub low_01pct_fps: Option<f64>,
    pub cpu_usage_pct: Option<Range>,
    pub cpu_temperature_c: Option<Range>,
    pub cpu_clock_mhz: Option<Range>,
    pub gpu_usage_pct: Option<Range>,
    pub gpu_temperature_c: Option<Range>,
    pub gpu_clock_mhz: Option<Range>,
    /// Falta nas gravações de antes da 0.15.
    #[serde(default)]
    pub gpu_power_w: Option<Range>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub average: f64,
    pub max: f64,
}

/// Sensores, uma vez por segundo. Sem leitura é `None`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionReading {
    pub at_s: f64,
    pub cpu_usage_pct: Option<f64>,
    pub cpu_temperature_c: Option<f64>,
    pub cpu_clock_mhz: Option<f64>,
    pub gpu_usage_pct: Option<f64>,
    pub gpu_temperature_c: Option<f64>,
    pub gpu_clock_mhz: Option<f64>,
    #[serde(default)]
    pub gpu_power_w: Option<f64>,
}

/// Andamento, para a tela e o painel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecordingStatus {
    pub game: Game,
    pub elapsed_s: f64,
    pub limit_s: Option<f64>,
    pub marks: usize,
}

pub(crate) struct Recording {
    id: u64,
    game: Game,
    pc: PcSetup,
    pub pid: u32,
    started: Instant,
    limit: Duration,
    has_limit: bool,
    ended: Option<(Instant, SessionEnd)>,
    /// (instante no relógio do PresentMon, duração), em ms, por superfície.
    chains: HashMap<u64, Vec<(f64, f64)>>,
    readings: Vec<SessionReading>,
    marks_s: Vec<f64>,
    /// A placa principal quando a gravação começou.
    gpu: Option<String>,
}

impl Recording {
    pub fn new(
        id: u64,
        game: Game,
        pc: PcSetup,
        pid: u32,
        limit: Option<Duration>,
        now: Instant,
    ) -> Self {
        Self {
            id,
            game,
            pc,
            pid,
            started: now,
            limit: limit.unwrap_or(MAX_DURATION).min(MAX_DURATION),
            has_limit: limit.is_some(),
            ended: None,
            chains: HashMap::new(),
            readings: Vec::new(),
            marks_s: Vec::new(),
            gpu: None,
        }
    }

    pub fn add_frame(&mut self, frame: &Frame) {
        if frame.pid == self.pid {
            self.chains
                .entry(frame.swap_chain)
                .or_default()
                .push((frame.time_ms, frame.frame_ms));
        }
    }

    pub fn add_reading(&mut self, snapshot: &Snapshot, now: Instant) {
        if self.ended.is_some() {
            return;
        }
        // Trocar a placa principal no meio não mistura as duas.
        if self.gpu.is_none() {
            self.gpu = snapshot.gpus.first().map(|gpu| gpu.id.clone());
        }
        let gpu = snapshot
            .gpus
            .iter()
            .find(|gpu| Some(&gpu.id) == self.gpu.as_ref());
        self.readings.push(SessionReading {
            at_s: self.seconds(now),
            cpu_usage_pct: snapshot.cpu.usage_pct,
            cpu_temperature_c: snapshot.cpu.temperature_c,
            cpu_clock_mhz: snapshot.cpu.clock_mhz,
            gpu_usage_pct: gpu.and_then(|g| g.usage_pct),
            gpu_temperature_c: gpu.and_then(|g| g.temperature_c),
            gpu_clock_mhz: gpu.and_then(|g| g.core_clock_mhz),
            gpu_power_w: gpu.and_then(|g| g.power_w),
        });
    }

    pub fn mark(&mut self, now: Instant) {
        if self.ended.is_none() {
            self.marks_s.push(self.seconds(now));
        }
    }

    pub fn stop(&mut self, now: Instant) {
        self.end(now, SessionEnd::Stopped);
    }

    /// Encerra pelo tempo ou porque o jogo fechou. `true` quando já dá para montar o resultado.
    pub fn update(&mut self, now: Instant, game_closed: bool) -> bool {
        let limit = self.started + self.limit;
        if now >= limit {
            self.end(limit, SessionEnd::TimeLimit);
        } else if game_closed {
            self.end(now, SessionEnd::GameClosed);
        }
        self.ended
            .is_some_and(|(end, _)| now.duration_since(end) >= SETTLE)
    }

    pub fn status(&self, now: Instant) -> Option<RecordingStatus> {
        self.ended.is_none().then(|| RecordingStatus {
            game: self.game.clone(),
            elapsed_s: self.seconds(now),
            limit_s: self.has_limit.then_some(self.limit.as_secs_f64()),
            marks: self.marks_s.len(),
        })
    }

    /// `clock` é o instante em que o relógio do PresentMon marcava zero.
    pub fn finish(self, clock: Option<Instant>) -> Result<Session> {
        let (ended, end) = self.ended.unwrap_or((Instant::now(), SessionEnd::Stopped));
        let duration_s = ended.duration_since(self.started).as_secs_f64();
        let seconds = |time_ms: f64| {
            let at = clock.map(|zero| zero + Duration::from_secs_f64(time_ms.max(0.0) / 1000.0));
            at.map(|at| match at.checked_duration_since(self.started) {
                Some(after) => after.as_secs_f64(),
                None => -self.started.duration_since(at).as_secs_f64(),
            })
        };
        let frames: Vec<(f64, f64)> = self
            .chains
            .values()
            .map(|frames| {
                frames
                    .iter()
                    .filter_map(|(time, ms)| Some((seconds(*time)?, *ms)))
                    // Quadros que estavam a caminho quando a gravação começou ou parou.
                    .filter(|(at, _)| (0.0..=duration_s).contains(at))
                    .collect::<Vec<_>>()
            })
            .max_by_key(Vec::len)
            .unwrap_or_default();
        if frames.is_empty() {
            bail!(
                "nenhum quadro de {} chegou durante a gravação",
                self.game.name
            );
        }
        let times: Vec<f64> = frames.iter().map(|(_, ms)| *ms).collect();
        Ok(Session {
            summary: SessionSummary {
                id: self.id,
                game: self.game,
                pc: self.pc,
                note: String::new(),
                duration_s,
                end,
                stats: stats(&times, &self.readings),
            },
            frame_at_s: frames.iter().map(|(at, _)| *at as f32).collect(),
            frame_ms: times.iter().map(|ms| *ms as f32).collect(),
            readings: self.readings,
            marks_s: self.marks_s,
        })
    }

    fn end(&mut self, at: Instant, reason: SessionEnd) {
        self.ended.get_or_insert((at, reason));
    }

    fn seconds(&self, now: Instant) -> f64 {
        now.duration_since(self.started).as_secs_f64()
    }
}

fn stats(frames: &[f64], readings: &[SessionReading]) -> SessionStats {
    let range = |sensor: fn(&SessionReading) -> Option<f64>| {
        let values: Vec<f64> = readings.iter().filter_map(sensor).collect();
        let max = values.iter().copied().reduce(f64::max)?;
        Some(Range {
            average: values.iter().sum::<f64>() / values.len() as f64,
            max,
        })
    };
    SessionStats {
        frames: frames.len(),
        average_fps: 1000.0 * frames.len() as f64 / frames.iter().sum::<f64>(),
        low_1pct_fps: slowest_fps(frames.to_vec(), 100, LOW_1PCT_MIN_FRAMES),
        low_01pct_fps: slowest_fps(frames.to_vec(), 1000, LOW_01PCT_MIN_FRAMES),
        cpu_usage_pct: range(|r| r.cpu_usage_pct),
        cpu_temperature_c: range(|r| r.cpu_temperature_c),
        cpu_clock_mhz: range(|r| r.cpu_clock_mhz),
        gpu_usage_pct: range(|r| r.gpu_usage_pct),
        gpu_temperature_c: range(|r| r.gpu_temperature_c),
        gpu_clock_mhz: range(|r| r.gpu_clock_mhz),
        gpu_power_w: range(|r| r.gpu_power_w),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Better,
    Worse,
    Same,
}

/// Diferença de "antes" para "depois".
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Change {
    pub difference: f64,
    pub percent: f64,
    pub verdict: Verdict,
}

/// Campo `None` quando falta a medida em uma das duas gravações.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    pub average_fps: Change,
    pub low_1pct_fps: Option<Change>,
    pub low_01pct_fps: Option<Change>,
    /// Média, em °C. Negativo é mais fria.
    pub gpu_temperature_c: Option<f64>,
    /// Uma gravação durou mais que o dobro da outra.
    pub very_different_durations: bool,
    /// Peça, driver ou Windows diferente entre as duas.
    pub pc_changed: bool,
}

pub fn compare(before: &SessionSummary, after: &SessionSummary) -> Result<Comparison> {
    if !before.game.is_same(&after.game) {
        bail!("as gravações são de jogos diferentes");
    }
    let (a, b) = (&before.stats, &after.stats);
    let optional = |a: Option<f64>, b: Option<f64>| Some(change(a?, b?));
    let (short, long) = if before.duration_s < after.duration_s {
        (before.duration_s, after.duration_s)
    } else {
        (after.duration_s, before.duration_s)
    };
    Ok(Comparison {
        average_fps: change(a.average_fps, b.average_fps),
        low_1pct_fps: optional(a.low_1pct_fps, b.low_1pct_fps),
        low_01pct_fps: optional(a.low_01pct_fps, b.low_01pct_fps),
        gpu_temperature_c: a
            .gpu_temperature_c
            .zip(b.gpu_temperature_c)
            .map(|(a, b)| b.average - a.average),
        very_different_durations: long > 2.0 * short,
        pc_changed: before.pc != after.pc,
    })
}

fn change(before: f64, after: f64) -> Change {
    let percent = 100.0 * (after - before) / before;
    Change {
        difference: after - before,
        percent,
        verdict: if percent >= SAME_PCT {
            Verdict::Better
        } else if percent <= -SAME_PCT {
            Verdict::Worse
        } else {
            Verdict::Same
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn game(path: &str) -> Game {
        Game {
            name: "Jogo".into(),
            path: Some(path.into()),
        }
    }

    fn frame(pid: u32, chain: u64, time_ms: f64, frame_ms: f64) -> Frame {
        Frame {
            pid,
            swap_chain: chain,
            time_ms,
            frame_ms,
        }
    }

    /// 100 s a 100 FPS, começando 5 s depois do zero do PresentMon.
    pub fn session() -> Session {
        let zero = Instant::now();
        let start = zero + Duration::from_secs(5);
        let limit = Some(Duration::from_secs(100));
        let mut recording =
            Recording::new(1, game(r"C:\a.exe"), PcSetup::default(), 7, limit, start);
        for index in 0..12_000u32 {
            let time = f64::from(index) * 10.0 + 5.0;
            // 10 engasgos de 40 ms: exatamente 0,1% dos 10 mil quadros gravados.
            let ms = if (1_000..1_010).contains(&index) {
                40.0
            } else {
                10.0
            };
            recording.add_frame(&frame(7, 1, time, ms));
        }
        recording.add_frame(&frame(7, 2, 6_000.0, 500.0));
        recording.add_frame(&frame(8, 3, 6_000.0, 500.0));
        recording.mark(start + Duration::from_secs(20));
        for (second, temperature) in [(1, Some(60.0)), (2, None), (3, Some(70.0))] {
            recording.readings.push(SessionReading {
                at_s: f64::from(second),
                gpu_temperature_c: temperature,
                ..Default::default()
            });
        }
        assert!(!recording.update(start + Duration::from_secs(99), false));
        assert!(!recording.update(start + Duration::from_secs(100), false));
        assert!(recording.update(start + Duration::from_secs(102), false));
        recording.finish(Some(zero)).unwrap()
    }

    #[test]
    fn only_frames_inside_the_recording_count() {
        let session = session();
        let stats = &session.summary.stats;
        assert_eq!(stats.frames, 10_000);
        assert_eq!(session.summary.end, SessionEnd::TimeLimit);
        assert_eq!(session.summary.duration_s, 100.0);
        assert!((stats.average_fps - 1e7 / 100_300.0).abs() < 1e-6);
        assert!((stats.low_01pct_fps.unwrap() - 25.0).abs() < 1e-6);
        // 10 quadros de 40 ms e 90 de 10 ms.
        assert!((stats.low_1pct_fps.unwrap() - 1e5 / 1_300.0).abs() < 1e-6);
        assert_eq!(session.marks_s, [20.0]);
    }

    #[test]
    fn missing_readings_stay_missing() {
        let stats = session().summary.stats;
        assert_eq!(
            stats.gpu_temperature_c,
            Some(Range {
                average: 65.0,
                max: 70.0
            })
        );
        assert_eq!(stats.cpu_temperature_c, None);
    }

    #[test]
    fn recordings_from_before_the_power_reading_still_open() {
        let mut old = serde_json::to_value(session()).unwrap();
        let stats = old["summary"]["stats"].as_object_mut().unwrap();
        assert!(stats.remove("gpu_power_w").is_some());
        for reading in old["readings"].as_array_mut().unwrap() {
            reading.as_object_mut().unwrap().remove("gpu_power_w");
        }
        assert_eq!(serde_json::from_value::<Session>(old).unwrap(), session());
    }

    #[test]
    fn short_recording_has_no_lows_and_empty_one_fails() {
        let now = Instant::now();
        let mut recording = Recording::new(1, game("a"), PcSetup::default(), 7, None, now);
        assert_eq!(recording.status(now).unwrap().limit_s, None);
        for index in 0..50u32 {
            recording.add_frame(&frame(7, 1, f64::from(index) * 10.0, 10.0));
        }
        recording.update(now + Duration::from_secs(1), true);
        let session = recording.finish(Some(now)).unwrap();
        assert_eq!(session.summary.end, SessionEnd::GameClosed);
        assert_eq!(session.summary.stats.low_1pct_fps, None);
        assert_eq!(session.summary.stats.low_01pct_fps, None);

        let empty = Recording::new(1, game("a"), PcSetup::default(), 7, None, now);
        assert!(empty.finish(Some(now)).is_err());
    }

    #[test]
    fn comparison_needs_the_same_game_and_both_values() {
        let before = session().summary;
        let mut after = before.clone();
        after.game.path = Some(r"c:\A.EXE".into());
        after.stats.average_fps = before.stats.average_fps * 1.10;
        after.stats.low_1pct_fps = before.stats.low_1pct_fps.map(|fps| fps * 0.9);
        after.stats.low_01pct_fps = None;
        after.stats.gpu_temperature_c = Some(Range {
            average: 62.0,
            max: 70.0,
        });
        let result = compare(&before, &after).unwrap();
        assert!((result.average_fps.percent - 10.0).abs() < 1e-9);
        assert_eq!(result.average_fps.verdict, Verdict::Better);
        assert_eq!(result.low_1pct_fps.unwrap().verdict, Verdict::Worse);
        assert_eq!(result.low_01pct_fps, None);
        assert_eq!(result.gpu_temperature_c, Some(-3.0));
        assert!(!result.very_different_durations);
        assert!(!result.pc_changed);
        after.pc.gpu_driver = Some("2".into());
        after.duration_s = 201.0;
        let result = compare(&before, &after).unwrap();
        assert!(result.pc_changed && result.very_different_durations);
        assert_eq!(change(100.0, 102.0).verdict, Verdict::Same);

        after.game = game(r"C:\b.exe");
        assert!(compare(&before, &after).is_err());
    }
}
