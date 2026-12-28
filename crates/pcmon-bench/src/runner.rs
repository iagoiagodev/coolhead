//! Fila de testes: roda um por vez, vigia a temperatura e só salva se todos terminarem.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Result, bail};
use pcmon_core::{CpuSample, GpuSample, PcSetup, Range, Snapshot, read_system_info};
use serde::Serialize;

use crate::probe::{Live, Phase, Probe};
use crate::store::{BenchStore, Outcome};
use crate::{Part, Score, VERSION, cpu, disk, gpu, memory};

/// Leituras seguidas no limite antes de parar. Um pico de um segundo não conta.
const HOT_READINGS: u32 = 3;

#[derive(Debug, Clone, Copy)]
pub struct Durations {
    pub one_core: Duration,
    pub all_cores: Duration,
    pub scene: Duration,
    pub latency: Duration,
    pub speed: Duration,
    /// Gravação e leitura, cada uma.
    pub disk: Duration,
}

impl Default for Durations {
    fn default() -> Self {
        let seconds = Duration::from_secs;
        Self {
            one_core: seconds(15),
            all_cores: seconds(40),
            scene: seconds(60),
            latency: seconds(8),
            speed: seconds(10),
            disk: seconds(8),
        }
    }
}

impl Durations {
    /// Com o aquecimento de cada parte. O disco costuma acabar antes.
    fn of(&self, part: Part) -> f64 {
        let warm = |duration: Duration| duration.as_secs_f64() * 1.1;
        match part {
            Part::Cpu => warm(self.one_core) + warm(self.all_cores),
            Part::Gpu => warm(self.scene) + 1.0,
            Part::Memory => warm(self.speed) + self.latency.as_secs_f64() + 2.0,
            Part::Disk => 3.0 * self.disk.as_secs_f64(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Sensor {
    pub now: Option<f64>,
    pub range: Option<Range>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QueueItem {
    pub part: Part,
    pub seconds: f64,
    pub score: Option<Score>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunView {
    pub queue: Vec<QueueItem>,
    /// Posição na fila do teste em andamento.
    pub current: usize,
    pub elapsed_s: f64,
    pub total_s: f64,
    pub phase: Phase,
    /// Na unidade da fase.
    pub value: Option<f64>,
    pub chart: Vec<f32>,
    /// Média e quadro mais lento desde o começo da cena, em ms. Só na placa de vídeo.
    pub frame_ms: Option<Range>,
    pub temperature_c: Sensor,
    pub clock_mhz: Sensor,
    pub power_w: Sensor,
    pub fan_pct: Sensor,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunEnd {
    Finished,
    Stopped,
    TooHot { part: Part },
    Failed { part: Part, reason: String },
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct View {
    pub run: Option<RunView>,
    /// Como acabou o último teste desde que o app abriu.
    pub end: Option<RunEnd>,
}

/// O que os sensores disseram numa leitura, para uma peça.
#[derive(Clone, Copy, Default)]
struct Reading {
    temperature: Option<f64>,
    clock: Option<f64>,
    power: Option<f64>,
    fan: Option<f64>,
    /// Durante a medida principal. As outras só contam para a temperatura.
    main: bool,
}

struct Run {
    /// A placa que o teste usa. Só os sensores dela contam.
    gpu: Option<String>,
    probe: Arc<Probe>,
    queue: Vec<QueueItem>,
    current: usize,
    part_started: Instant,
    readings: Vec<Reading>,
    hot: [u32; 2],
    too_hot: Option<Part>,
}

#[derive(Default)]
struct State {
    run: Option<Run>,
    end: Option<RunEnd>,
}

pub struct Bench {
    store: BenchStore,
    disk_folder: PathBuf,
    durations: Durations,
    state: Mutex<State>,
    thread: Mutex<Option<JoinHandle<()>>>,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Bench {
    /// `disk_folder` escolhe o disco testado. `changed` avisa quando um teste começa ou acaba.
    pub fn new(
        store: BenchStore,
        disk_folder: PathBuf,
        durations: Durations,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            store,
            disk_folder,
            durations,
            state: Mutex::default(),
            thread: Mutex::default(),
            changed: Box::new(changed),
        })
    }

    pub fn store(&self) -> &BenchStore {
        &self.store
    }

    /// Modelo do disco que o teste usa.
    pub fn disk_model(&self) -> Option<String> {
        disk::model(&self.disk_folder)
    }

    /// Segundos de cada teste.
    pub fn seconds(&self, part: Part) -> f64 {
        self.durations.of(part)
    }

    pub fn start(self: &Arc<Self>, parts: &[Part]) -> Result<()> {
        if parts.is_empty() {
            bail!("escolha o que testar");
        }
        let mut thread = self.thread.lock().unwrap();
        {
            let mut state = self.state();
            if state.run.is_some() {
                bail!("já existe um teste em andamento");
            }
            state.end = None;
            state.run = Some(Run {
                gpu: gpu::name(),
                probe: Arc::default(),
                queue: parts
                    .iter()
                    .map(|part| QueueItem {
                        part: *part,
                        seconds: self.seconds(*part),
                        score: None,
                    })
                    .collect(),
                current: 0,
                part_started: Instant::now(),
                readings: Vec::new(),
                hot: [0; 2],
                too_hot: None,
            });
        }
        let bench = Arc::clone(self);
        let parts = parts.to_vec();
        *thread = Some(std::thread::spawn(move || {
            let end = bench.run_all(&parts);
            *bench.state() = State {
                run: None,
                end: Some(end),
            };
            (bench.changed)();
        }));
        drop(thread);
        (self.changed)();
        Ok(())
    }

    pub fn stop(&self) {
        if let Some(run) = &self.state().run {
            run.probe.stop();
        }
    }

    /// Para e espera acabar, para o app fechar sem deixar arquivo para trás.
    pub fn close(&self) {
        self.stop();
        let thread = self.thread.lock().unwrap().take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    pub fn view(&self) -> View {
        let state = self.state();
        View {
            run: state.run.as_ref().map(view),
            end: state.end.clone(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.state().run.is_some()
    }

    /// Recebe os sensores uma vez por segundo e para o teste se uma peça ficar no limite.
    pub fn add_snapshot(&self, snapshot: &Snapshot) {
        let mut state = self.state();
        let Some(run) = &mut state.run else {
            return;
        };
        let phase = run.probe.live().phase;
        let part = run.queue[run.current].part;
        let gpu = snapshot
            .gpus
            .iter()
            .find(|gpu| run.gpu.as_ref() == Some(&gpu.name));
        run.readings.push(read(part, phase, &snapshot.cpu, gpu));

        let limits = [
            (snapshot.cpu.temperature_c, snapshot.cpu.temperature_max_c),
            gpu.map_or((None, None), |g| (g.temperature_c, g.temperature_max_c)),
        ];
        for (index, limit) in limits.into_iter().enumerate() {
            let at_limit = matches!(limit, (Some(now), Some(max)) if now >= max);
            run.hot[index] = if at_limit { run.hot[index] + 1 } else { 0 };
            if run.hot[index] >= HOT_READINGS && run.too_hot.is_none() {
                run.too_hot = Some([Part::Cpu, Part::Gpu][index]);
                run.probe.stop();
            }
        }
    }

    fn run_all(&self, parts: &[Part]) -> RunEnd {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_millis() as u64);
        let Some(probe) = self.state().run.as_ref().map(|run| Arc::clone(&run.probe)) else {
            return RunEnd::Stopped;
        };
        let pc = PcSetup::from(&read_system_info());
        let mut outcomes = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            if let Some(run) = &mut self.state().run {
                run.current = index;
                run.part_started = Instant::now();
                run.readings.clear();
            }
            probe.begin(Phase::Preparing);
            (self.changed)();
            let result = probe.check().and_then(|()| self.run_part(*part, &probe));
            let mut state = self.state();
            let Some(run) = &mut state.run else {
                return RunEnd::Stopped;
            };
            // O pedido de parar vale mesmo se chegar no último instante.
            if probe.stopped() {
                return run
                    .too_hot
                    .map_or(RunEnd::Stopped, |part| RunEnd::TooHot { part });
            }
            let (score, device) = match result {
                Ok(done) => done,
                Err(error) => {
                    return RunEnd::Failed {
                        part: *part,
                        reason: error.to_string(),
                    };
                }
            };
            run.queue[index].score = Some(score.clone());
            let live = probe.live();
            outcomes.push(Outcome {
                id,
                version: VERSION,
                score,
                device,
                chart: live.chart,
                worst: live.worst,
                temperature_c: range(&run.readings, |r| r.temperature),
                clock_mhz: range(&run.readings, |r| r.clock.filter(|_| r.main)),
                power_w: range(&run.readings, |r| r.power.filter(|_| r.main)),
                pc: pc.clone(),
                note: String::new(),
            });
        }
        for outcome in &outcomes {
            if let Err(error) = self.store.save(outcome) {
                return RunEnd::Failed {
                    part: outcome.score.part(),
                    reason: format!("não consegui salvar o resultado: {error}"),
                };
            }
        }
        RunEnd::Finished
    }

    fn run_part(&self, part: Part, probe: &Probe) -> Result<(Score, Option<String>)> {
        let times = &self.durations;
        Ok(match part {
            Part::Cpu => (cpu::run(probe, times.one_core, times.all_cores)?, None),
            Part::Gpu => {
                let (score, name) = gpu::run(probe, times.scene)?;
                (score, Some(name))
            }
            Part::Memory => (memory::run(probe, times.latency, times.speed)?, None),
            Part::Disk => {
                let score = disk::run(probe, &self.disk_folder, times.disk)?;
                (score, self.disk_model())
            }
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

fn read(part: Part, phase: Phase, cpu: &CpuSample, gpu: Option<&GpuSample>) -> Reading {
    let main = phase.is_main();
    match part {
        Part::Cpu => Reading {
            temperature: cpu.temperature_c,
            clock: cpu.clock_mhz,
            power: cpu.power_w,
            fan: None,
            main,
        },
        Part::Gpu => gpu.map_or_else(Reading::default, |gpu| Reading {
            temperature: gpu.temperature_c,
            clock: gpu.core_clock_mhz,
            power: gpu.power_w,
            fan: gpu.fan_pct,
            main,
        }),
        Part::Memory | Part::Disk => Reading::default(),
    }
}

fn range(readings: &[Reading], pick: impl Fn(&Reading) -> Option<f64>) -> Option<Range> {
    let values: Vec<f64> = readings.iter().filter_map(pick).collect();
    Some(Range {
        average: values.iter().sum::<f64>() / values.len() as f64,
        max: values.iter().copied().reduce(f64::max)?,
    })
}

fn view(run: &Run) -> RunView {
    let Live {
        phase,
        value,
        chart,
        frame_ms,
        ..
    } = run.probe.live();
    let sensor = |pick: fn(&Reading) -> Option<f64>| Sensor {
        now: run.readings.last().and_then(pick),
        range: range(&run.readings, pick),
    };
    let before: f64 = run.queue[..run.current].iter().map(|i| i.seconds).sum();
    // Se uma parte passar do previsto, a barra espera em vez de invadir a próxima.
    let part = run.part_started.elapsed().as_secs_f64();
    RunView {
        elapsed_s: before + part.min(run.queue[run.current].seconds),
        total_s: run.queue.iter().map(|item| item.seconds).sum(),
        queue: run.queue.clone(),
        current: run.current,
        phase,
        value,
        chart,
        frame_ms,
        temperature_c: sensor(|r| r.temperature),
        clock_mhz: sensor(|r| r.clock),
        power_w: sensor(|r| r.power),
        fan_pct: sensor(|r| r.fan),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcmon_core::{FpsState, MemorySample};

    fn bench(name: &str, all_cores: Duration) -> (Arc<Bench>, PathBuf) {
        let folder = std::env::temp_dir().join(format!("coolhead-{name}-{}", std::process::id()));
        let short = Duration::from_millis(100);
        let durations = Durations {
            one_core: short,
            all_cores,
            scene: short,
            latency: short,
            speed: short,
            disk: short,
        };
        let store = BenchStore::open(&folder).unwrap();
        let bench = Bench::new(store, folder.clone(), durations, || ());
        (bench, folder)
    }

    fn snapshot(temperature: f64) -> Snapshot {
        Snapshot {
            timestamp_ms: 0,
            cpu: CpuSample {
                temperature_c: Some(temperature),
                temperature_max_c: Some(90.0),
                clock_mhz: Some(4000.0),
                ..Default::default()
            },
            memory: MemorySample::default(),
            gpus: Vec::new(),
            disks: Vec::new(),
            networks: Vec::new(),
            board: Default::default(),
            fps_state: FpsState::Off,
            fps: None,
        }
    }

    fn wait(bench: &Bench) -> RunEnd {
        let start = Instant::now();
        while bench.is_running() {
            assert!(start.elapsed() < Duration::from_secs(60), "teste preso");
            std::thread::sleep(Duration::from_millis(10));
        }
        bench.view().end.unwrap()
    }

    #[test]
    fn finished_run_is_saved_and_a_second_one_waits() {
        let (bench, folder) = bench("fila", Duration::from_millis(100));
        bench.start(&[Part::Cpu]).unwrap();
        assert!(bench.start(&[Part::Disk]).is_err());
        assert_eq!(wait(&bench), RunEnd::Finished);
        let saved = bench.store().list().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].score.part(), Part::Cpu);
        assert_eq!(saved[0].version, VERSION);
        // Sem nenhuma leitura de sensor, nada é inventado.
        assert_eq!(saved[0].temperature_c, None);
        assert!(!saved[0].chart.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn heat_stops_only_after_three_readings_and_saves_nothing() {
        let (bench, folder) = bench("calor", Duration::from_secs(30));
        bench.start(&[Part::Cpu]).unwrap();
        for temperature in [90.0, 91.0, 89.0, 90.0, 90.0] {
            bench.add_snapshot(&snapshot(temperature));
        }
        let run = bench.view().run.unwrap();
        assert_eq!(run.temperature_c.range.unwrap().max, 91.0);
        assert!(bench.is_running());
        bench.add_snapshot(&snapshot(92.0));
        assert_eq!(wait(&bench), RunEnd::TooHot { part: Part::Cpu });
        assert!(bench.store().list().unwrap().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn stop_saves_nothing() {
        let (bench, folder) = bench("parar", Duration::from_secs(30));
        bench.start(&[Part::Cpu, Part::Disk]).unwrap();
        bench.close();
        assert_eq!(bench.view().end, Some(RunEnd::Stopped));
        assert!(bench.store().list().unwrap().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
