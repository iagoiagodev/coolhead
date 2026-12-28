//! O que o teste em andamento mostra, e o pedido de parar.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use pcmon_core::Range;
use serde::Serialize;

/// Pontos do gráfico de um teste inteiro.
pub const CHART_POINTS: u32 = 100;
/// Partes de mesmo tempo em que o retrato divide o teste da placa de vídeo.
pub const SLICES: usize = 144;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Preparing,
    OneCore,
    AllCores,
    Scene,
    Latency,
    Speed,
    Write,
    Read,
}

impl Phase {
    /// A medida principal da peça. É dela o gráfico, e só ela conta nas médias dos sensores.
    pub fn is_main(self) -> bool {
        matches!(
            self,
            Self::AllCores | Self::Scene | Self::Speed | Self::Read
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct Live {
    pub phase: Phase,
    /// Na unidade da fase: pontos, ms por quadro, ns, GB/s ou MB/s.
    pub value: Option<f64>,
    pub chart: Vec<f32>,
    /// O quadro mais demorado de cada parte do teste, em ms. Só na placa de vídeo.
    pub worst: Vec<f32>,
    /// Tempo dos quadros desde o começo da cena, em ms. Só na placa de vídeo.
    pub frame_ms: Option<Range>,
}

#[derive(Default)]
pub struct Probe {
    stop: AtomicBool,
    live: Mutex<Live>,
}

impl Probe {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> Result<()> {
        if self.stopped() {
            bail!("teste parado");
        }
        Ok(())
    }

    pub fn begin(&self, phase: Phase) {
        *self.live.lock().unwrap() = Live {
            phase,
            ..Live::default()
        };
    }

    pub fn add(&self, value: f64) {
        let mut live = self.live.lock().unwrap();
        live.value = Some(value);
        if live.phase.is_main() {
            live.chart.push(value as f32);
        }
    }

    /// O que a tela mostra agora, sem entrar no gráfico.
    pub fn show_frames(&self, now_ms: f64, so_far: Range) {
        let mut live = self.live.lock().unwrap();
        live.value = Some(now_ms);
        live.frame_ms = Some(so_far);
    }

    pub fn add_chart(&self, value: f64) {
        self.live.lock().unwrap().chart.push(value as f32);
    }

    pub fn set_worst(&self, worst: Vec<f32>) {
        self.live.lock().unwrap().worst = worst;
    }

    pub fn live(&self) -> Live {
        self.live.lock().unwrap().clone()
    }
}

/// Junta os quadros até completar `every_ms` e devolve a média deles.
pub struct Window {
    every_ms: f64,
    total_ms: f64,
    frames: u32,
}

impl Window {
    pub fn new(every_ms: f64) -> Self {
        Self {
            every_ms,
            total_ms: 0.0,
            frames: 0,
        }
    }

    pub fn add(&mut self, ms: f64) -> Option<f64> {
        self.total_ms += ms;
        self.frames += 1;
        if self.total_ms < self.every_ms {
            return None;
        }
        let average = self.total_ms / f64::from(self.frames);
        *self = Self::new(self.every_ms);
        Some(average)
    }
}

/// O quadro mais demorado em cada uma das `slices` partes de mesmo tempo. Um quadro que
/// atravessa duas partes conta nas duas, então nenhuma fica vazia.
pub fn worst_slices(frames: &[f64], slices: usize) -> Vec<f32> {
    let total: f64 = frames.iter().sum();
    let mut worst = vec![0.0_f32; slices];
    let mut start = 0.0;
    for &ms in frames {
        let slice = |at: f64| ((at / total * slices as f64) as usize).min(slices - 1);
        for value in &mut worst[slice(start)..=slice(start + ms)] {
            *value = value.max(ms as f32);
        }
        start += ms;
    }
    worst
}

/// Repete `work` em cada thread e devolve quanto foi feito por segundo, já multiplicado por
/// `scale`. O aquecimento não conta. `work` devolve o tanto que fez, ou `None` se errou a conta.
pub fn throughput<S>(
    probe: &Probe,
    phase: Phase,
    threads: usize,
    (warm_up, duration): (Duration, Duration),
    scale: f64,
    state: impl Fn(usize) -> S + Sync,
    work: impl Fn(&mut S) -> Option<u64> + Sync,
) -> Result<f64> {
    let done = AtomicU64::new(0);
    let finished = AtomicBool::new(false);
    let wrong = AtomicBool::new(false);
    let ready = std::sync::Barrier::new(threads + 1);
    let rate = std::thread::scope(|scope| {
        for index in 0..threads {
            let (done, finished, wrong, ready) = (&done, &finished, &wrong, &ready);
            let (state, work) = (&state, &work);
            scope.spawn(move || {
                let mut state = state(index);
                ready.wait();
                while !finished.load(Ordering::Relaxed) {
                    match work(&mut state) {
                        Some(amount) => {
                            done.fetch_add(amount, Ordering::Relaxed);
                        }
                        None => {
                            wrong.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
            });
        }
        ready.wait();
        let read = || (Instant::now(), done.load(Ordering::Relaxed));
        let per_second = |(from, before): (Instant, u64), (to, after): (Instant, u64)| {
            (after - before) as f64 / to.duration_since(from).as_secs_f64() * scale
        };
        let halted = || probe.stopped() || wrong.load(Ordering::Relaxed);
        let begin = Instant::now();
        while begin.elapsed() < warm_up && !halted() {
            std::thread::sleep(Duration::from_millis(20).min(warm_up));
        }
        probe.begin(phase);
        let start = read();
        let mut last = start;
        for point in 1..=CHART_POINTS {
            let next = start.0 + duration * point / CHART_POINTS;
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            if halted() {
                break;
            }
            let now = read();
            probe.add(per_second(last, now));
            last = now;
        }
        finished.store(true, Ordering::Relaxed);
        per_second(start, last)
    });
    probe.check()?;
    if wrong.load(Ordering::Relaxed) {
        bail!("uma conta deu resultado errado; o processador ou a memória pode estar instável");
    }
    Ok(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: (Duration, Duration) = (Duration::from_millis(5), Duration::from_millis(200));

    #[test]
    fn rate_counts_every_thread_and_fills_the_chart() {
        let probe = Probe::default();
        let nap = |_: &mut ()| {
            std::thread::sleep(Duration::from_millis(1));
            Some(10)
        };
        let one = throughput(&probe, Phase::OneCore, 1, SHORT, 1.0, |_| (), nap).unwrap();
        assert!(probe.live().chart.is_empty());
        let four = throughput(&probe, Phase::AllCores, 4, SHORT, 1.0, |_| (), nap).unwrap();
        assert!(four > one * 2.0, "{one} {four}");
        assert_eq!(probe.live().chart.len(), CHART_POINTS as usize);
    }

    #[test]
    fn each_slice_keeps_its_longest_frame() {
        let mut frames = vec![10.0; 100];
        frames[55] = 40.0;
        let worst = worst_slices(&frames, 10);
        assert_eq!(worst.len(), 10);
        assert_eq!(worst.iter().filter(|ms| **ms == 40.0).count(), 1);
        assert!(worst.iter().all(|ms| *ms >= 10.0));
        // Um quadro só, mais longo que uma parte, preenche todas.
        assert_eq!(worst_slices(&[500.0], 4), [500.0; 4]);
    }

    #[test]
    fn window_averages_and_starts_over() {
        let mut window = Window::new(30.0);
        assert_eq!(window.add(10.0), None);
        assert_eq!(window.add(20.0), Some(15.0));
        assert_eq!(window.add(29.0), None);
        assert_eq!(window.add(1.0), Some(15.0));
    }

    #[test]
    fn wrong_result_and_stop_give_no_score() {
        let probe = Probe::default();
        let wrong = throughput(&probe, Phase::AllCores, 2, SHORT, 1.0, |_| (), |()| None);
        assert!(wrong.unwrap_err().to_string().contains("errado"));
        probe.stop();
        let stopped = throughput(&probe, Phase::AllCores, 2, SHORT, 1.0, |_| (), |()| Some(1));
        assert!(stopped.unwrap_err().to_string().contains("parado"));
    }
}
