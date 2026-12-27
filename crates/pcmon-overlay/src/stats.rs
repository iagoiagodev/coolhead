//! Contas do FPS a partir do tempo entre um quadro e outro. Rodam dentro do jogo.

use std::collections::VecDeque;
use std::time::Instant;

/// Mais que isso é jogo parado ou minimizado, não um quadro lento.
const PAUSE_MS: f64 = 2_000.0;
const NOW_MS: f64 = 1_000.0;
/// Cada ponto do gráfico guarda o quadro mais lento deste intervalo.
const POINT_MS: f64 = 50.0;
const POINTS: usize = 120;
/// Faixas de 0,1 ms até a pausa, cada uma 1% maior que a anterior: a memória não cresce com o jogo.
const FIRST_MS: f64 = 0.1;
const STEP: f64 = 1.01;
const BANDS: usize = 1_024;

#[derive(Clone, Copy, Default)]
struct Total {
    frames: u64,
    ms: f64,
}

impl Total {
    fn add(&mut self, ms: f64) {
        self.frames += 1;
        self.ms += ms;
    }

    fn fps(self) -> Option<f64> {
        (self.frames > 0).then_some(1_000.0 * self.frames as f64 / self.ms)
    }
}

pub struct FrameStats {
    last: Option<Instant>,
    /// Quadros do último segundo.
    recent: VecDeque<f64>,
    recent_ms: f64,
    chart: VecDeque<f32>,
    point: Total,
    slowest_in_point: f64,
    all: Total,
    bands: Vec<Total>,
}

impl Default for FrameStats {
    fn default() -> Self {
        Self {
            last: None,
            recent: VecDeque::new(),
            recent_ms: 0.0,
            chart: VecDeque::new(),
            point: Total::default(),
            slowest_in_point: 0.0,
            all: Total::default(),
            bands: vec![Total::default(); BANDS],
        }
    }
}

impl FrameStats {
    /// Chame uma vez por quadro.
    pub fn tick(&mut self, now: Instant) {
        if let Some(last) = self.last.replace(now) {
            self.add((now - last).as_secs_f64() * 1_000.0);
        }
    }

    pub fn add(&mut self, ms: f64) {
        if ms <= 0.0 {
            return;
        }
        if ms >= PAUSE_MS {
            self.pause();
            return;
        }
        self.recent.push_back(ms);
        self.recent_ms += ms;
        while self.recent_ms > NOW_MS && self.recent.len() > 1 {
            self.recent_ms -= self.recent.pop_front().unwrap_or_default();
        }

        self.point.add(ms);
        self.slowest_in_point = self.slowest_in_point.max(ms);
        if self.point.ms >= POINT_MS {
            if self.chart.len() == POINTS {
                self.chart.pop_front();
            }
            self.chart.push_back(self.slowest_in_point as f32);
            self.point = Total::default();
            self.slowest_in_point = 0.0;
        }

        self.all.add(ms);
        let band = ((ms / FIRST_MS).ln() / STEP.ln()).max(0.0) as usize;
        self.bands[band.min(BANDS - 1)].add(ms);
    }

    /// Parou de desenhar: não há FPS agora. As contas continuam.
    pub fn pause(&mut self) {
        self.recent.clear();
        self.recent_ms = 0.0;
    }

    /// A média, o 1% e o 0,1% recomeçam. O FPS atual e o gráfico continuam.
    pub fn reset(&mut self) {
        self.all = Total::default();
        self.bands.fill(Total::default());
    }

    pub fn fps(&self) -> Option<f64> {
        (self.recent_ms > 0.0).then_some(1_000.0 * self.recent.len() as f64 / self.recent_ms)
    }

    pub fn average(&self) -> Option<f64> {
        self.all.fps()
    }

    /// FPS médio do 1% de quadros mais lentos.
    pub fn low_1(&self) -> Option<f64> {
        self.slowest(100)
    }

    /// FPS médio do 0,1% de quadros mais lentos.
    pub fn low_01(&self) -> Option<f64> {
        self.slowest(1_000)
    }

    /// Tempo dos quadros em ms, do mais antigo para o mais novo.
    pub fn chart(&self) -> impl Iterator<Item = f32> {
        self.chart.iter().copied()
    }

    fn slowest(&self, one_in: u64) -> Option<f64> {
        let wanted = self.all.frames / one_in;
        let mut slowest = Total::default();
        for band in self.bands.iter().rev().filter(|band| band.frames > 0) {
            let frames = band.frames.min(wanted - slowest.frames);
            slowest.frames += frames;
            slowest.ms += band.ms * frames as f64 / band.frames as f64;
            if slowest.frames == wanted {
                break;
            }
        }
        slowest.fps()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(value: Option<f64>, expected: f64) {
        let value = value.unwrap();
        assert!((value / expected - 1.0).abs() < 0.01, "{value} {expected}");
    }

    #[test]
    fn numbers_match_the_frames() {
        let mut stats = FrameStats::default();
        assert_eq!(stats.fps(), None);
        for index in 0..10_000 {
            stats.add(match index % 1_000 {
                0 => 100.0,
                1..10 => 20.0,
                _ => 10.0,
            });
        }
        close(stats.fps(), 100.0);
        // Em cada mil quadros: um de 100 ms, nove de 20 ms e o resto de 10 ms.
        close(stats.average(), 1e6 / (100.0 + 180.0 + 9_900.0));
        close(stats.low_1(), 1e4 / 280.0);
        close(stats.low_01(), 10.0);
        assert_eq!(stats.chart().count(), POINTS);
    }

    #[test]
    fn short_sessions_have_no_lows_and_reset_starts_over() {
        let mut stats = FrameStats::default();
        (0..99).for_each(|_| stats.add(10.0));
        assert_eq!(stats.low_1(), None);
        stats.add(10.0);
        close(stats.low_1(), 100.0);
        assert_eq!(stats.low_01(), None);

        stats.reset();
        assert_eq!((stats.average(), stats.low_1()), (None, None));
        close(stats.fps(), 100.0);
        stats.add(5.0);
        close(stats.average(), 200.0);
    }

    #[test]
    fn a_pause_is_not_a_slow_frame() {
        let mut stats = FrameStats::default();
        (0..200).for_each(|_| stats.add(10.0));
        stats.add(60_000.0);
        assert_eq!(stats.fps(), None);
        close(stats.low_1(), 100.0);
        stats.add(1_999.0);
        close(stats.low_1(), 2_000.0 / 2_009.0);
    }
}
