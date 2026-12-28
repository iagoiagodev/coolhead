//! Junta uma leitura de todos os sensores.

use std::collections::BTreeMap;
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use sysinfo::System;

use crate::apps::{has_exited, open};
use crate::board::BoardReader;
use crate::cpu_driver::{CpuDriver, temperature_max_c};
use crate::cpu_link::{CpuLink, Reading};
use crate::disk_link::DiskLink;
use crate::fps::FpsReader;
use crate::gpu::GpuReader;
use crate::model::{
    BoardSample, BoardState, CpuDriverState, CpuSample, DiskSample, FpsState, MemorySample,
    NetworkSample, Snapshot, ThreadSample,
};
use crate::more_link::{More, MoreLink};
use crate::pdh::{Counter, Query};
use crate::session::{Game, PcSetup, Recording, RecordingStatus, Session};

const TOTAL: &str = "_Total";
const DRIVER_RETRY: Duration = Duration::from_secs(3);

pub struct Sampler {
    query: Query,
    cpu_usage: Option<Counter>,
    cpu_performance: Option<Counter>,
    cpu_base_clock: Option<Counter>,
    disk_idle: Option<Counter>,
    disk_read: Option<Counter>,
    disk_write: Option<Counter>,
    net_received: Option<Counter>,
    net_sent: Option<Counter>,
    system: System,
    gpu: GpuReader,
    cpu_driver: CpuDriver,
    /// Só quando o app não pode abrir o driver.
    cpu_link: Option<CpuLink>,
    /// Última procura pelo driver, enquanto ele falta: ele pode ser instalado com o app aberto.
    driver_checked: Instant,
    cpu_max_c: Option<f64>,
    board: BoardReader,
    /// Só quando o app não pode abrir o driver.
    more_link: Option<MoreLink>,
    disk_link: DiskLink,
    fps: Result<FpsReader, FpsState>,
    /// O jogo da gravação em andamento, para saber quando ele fecha.
    recorded_game: Option<OwnedHandle>,
    finished: Option<Result<Session>>,
}

impl Sampler {
    /// Já faz a primeira coleta. Espere cerca de 1 s antes de chamar [`Sampler::sample`],
    /// porque uso e velocidade são médias entre duas coletas.
    ///
    /// `presentmon` é o caminho do PresentMon; sem ele, o FPS fica desligado.
    pub fn new(presentmon: Option<&Path>) -> Result<Self> {
        let query = Query::new()?;
        let cpu_driver = CpuDriver::open();
        let cpu_state = cpu_driver.state();
        let board = BoardReader::open();
        let mut sampler = Self {
            // Tempo ocupado. % Processor Utility infla o uso quando o turbo está ativo.
            cpu_usage: query.add(r"\Processor Information(*)\% Processor Time"),
            cpu_performance: query.add(r"\Processor Information(*)\% Processor Performance"),
            cpu_base_clock: query.add(r"\Processor Information(*)\Processor Frequency"),
            disk_idle: query.add(r"\PhysicalDisk(*)\% Idle Time"),
            disk_read: query.add(r"\PhysicalDisk(*)\Disk Read Bytes/sec"),
            disk_write: query.add(r"\PhysicalDisk(*)\Disk Write Bytes/sec"),
            net_received: query.add(r"\Network Interface(*)\Bytes Received/sec"),
            net_sent: query.add(r"\Network Interface(*)\Bytes Sent/sec"),
            query,
            system: System::new()?,
            gpu: GpuReader::new(),
            cpu_link: (cpu_state == CpuDriverState::NeedsService).then(CpuLink::new),
            cpu_max_c: temperature_max_c().or(cpu_driver.temperature_max_c()),
            cpu_driver,
            driver_checked: Instant::now(),
            more_link: needs_service(cpu_state, board.state()).then(MoreLink::new),
            board,
            disk_link: DiskLink::new(),
            fps: presentmon.map_or(Err(FpsState::Off), |exe| {
                FpsReader::start(exe).map_err(|_| FpsState::Failed)
            }),
            recorded_game: None,
            finished: None,
        };
        sampler.query.collect()?;
        sampler.gpu.sample();
        sampler.cpu_driver.power_w();
        Ok(sampler)
    }

    pub fn sample(&mut self) -> Result<Snapshot> {
        self.query.collect()?;
        self.system.refresh_memory();
        let (fps_state, fps) = match &mut self.fps {
            Ok(reader) => reader.sample(),
            Err(state) => (*state, None),
        };
        self.find_driver();
        let more = self.more_link.as_ref().and_then(MoreLink::latest);
        let snapshot = Snapshot {
            timestamp_ms: unix_ms(),
            cpu: self.cpu(more.as_ref()),
            memory: MemorySample {
                total_bytes: self.system.total_memory(),
                used_bytes: self.system.used_memory(),
                available_bytes: self.system.available_memory(),
            },
            gpus: self.gpu.sample(),
            disks: self.disks(),
            networks: self.networks(),
            board: self.board(more),
            fps_state,
            fps,
        };
        self.record(&snapshot);
        Ok(snapshot)
    }

    /// Quadros de um programa depois de `after_ms`: (instante, duração), em ms.
    pub fn frames_after(&self, pid: u32, after_ms: f64) -> Vec<(f64, f64)> {
        self.fps
            .as_ref()
            .map_or_else(|_| Vec::new(), |reader| reader.frames_after(pid, after_ms))
    }

    /// Diz se alguém precisa do FPS agora. Só muda algo quando quem mede é o serviço.
    pub fn set_fps_needed(&mut self, needed: bool) {
        if let Ok(reader) = &mut self.fps {
            reader.set_needed(needed);
        }
    }

    /// Começa a gravar os quadros de um programa. Sem `limit`, vai até [`Sampler::stop_recording`].
    pub fn start_recording(
        &mut self,
        game: Game,
        pc: PcSetup,
        pid: u32,
        limit: Option<Duration>,
    ) -> Result<()> {
        let Ok(reader) = &self.fps else {
            bail!("o medidor de FPS está desligado");
        };
        if reader.state() != FpsState::Ready {
            bail!("falta permissão para medir FPS");
        }
        if self.recording_status().is_some() || reader.with_recording(|_| ()).is_some() {
            bail!("já existe uma gravação em andamento");
        }
        self.recorded_game = Some(open(pid).context("o programa já fechou")?);
        reader.start_recording(Recording::new(
            unix_ms(),
            game,
            pc,
            pid,
            limit,
            Instant::now(),
        ));
        Ok(())
    }

    /// O resultado sai em [`Sampler::take_finished`], cerca de 2 s depois.
    pub fn stop_recording(&self) {
        self.with_recording(|recording| recording.stop(Instant::now()));
    }

    pub fn mark(&self) {
        self.with_recording(|recording| recording.mark(Instant::now()));
    }

    pub fn recording_status(&self) -> Option<RecordingStatus> {
        self.with_recording(|recording| recording.status(Instant::now()))?
    }

    /// A gravação que acabou de terminar, uma única vez.
    pub fn take_finished(&mut self) -> Option<Result<Session>> {
        self.finished.take()
    }

    fn with_recording<T>(&self, action: impl FnOnce(&mut Recording) -> T) -> Option<T> {
        self.fps.as_ref().ok()?.with_recording(action)
    }

    fn record(&mut self, snapshot: &Snapshot) {
        let now = Instant::now();
        let closed = self.recorded_game.as_ref().is_some_and(has_exited);
        let done = self.with_recording(|recording| {
            recording.add_reading(snapshot, now);
            recording.update(now, closed)
        });
        if done == Some(true)
            && let Ok(reader) = &self.fps
            && let Some((recording, clock)) = reader.take_recording()
        {
            self.recorded_game = None;
            self.finished = Some(recording.finish(clock));
        }
    }

    fn find_driver(&mut self) {
        let no_cpu = self.cpu_driver.state() == CpuDriverState::NotInstalled;
        let no_board = self.board.state() == BoardState::NotInstalled;
        if !(no_cpu || no_board) || self.driver_checked.elapsed() < DRIVER_RETRY {
            return;
        }
        self.driver_checked = Instant::now();
        if no_cpu {
            self.cpu_driver = CpuDriver::open();
            self.cpu_max_c = self.cpu_max_c.or(self.cpu_driver.temperature_max_c());
        }
        if no_board {
            self.board = BoardReader::open();
        }
        let cpu = self.cpu_driver.state();
        if self.cpu_link.is_none() && cpu == CpuDriverState::NeedsService {
            self.cpu_link = Some(CpuLink::new());
        }
        if self.more_link.is_none() && needs_service(cpu, self.board.state()) {
            self.more_link = Some(MoreLink::new());
        }
    }

    fn board(&mut self, more: Option<More>) -> BoardSample {
        more.and_then(|more| more.board)
            .unwrap_or_else(|| self.board.sample())
    }

    fn cpu(&mut self, more: Option<&More>) -> CpuSample {
        let usage = self.query.values(self.cpu_usage);
        let performance = self.query.values(self.cpu_performance);
        let base = self.query.values(self.cpu_base_clock);
        let usage_of = |name: &str| usage.get(name).map(|v| v.clamp(0.0, 100.0));
        let clock_of = |name: &str| Some(base.get(name)? * performance.get(name)? / 100.0);

        let mut threads: Vec<_> = usage
            .keys()
            .chain(performance.keys())
            .filter_map(|name| Some((thread_index(name)?, name)))
            .collect();
        threads.sort_unstable();
        threads.dedup();

        let chip = self
            .cpu_link
            .as_ref()
            .and_then(CpuLink::latest)
            .unwrap_or_else(|| Reading {
                state: self.cpu_driver.state(),
                temperature_c: self.cpu_driver.temperature_c(),
                power_w: self.cpu_driver.power_w(),
            });

        CpuSample {
            usage_pct: usage_of(TOTAL),
            clock_mhz: clock_of(TOTAL),
            threads: threads
                .into_iter()
                .enumerate()
                .map(|(index, (_, name))| ThreadSample {
                    index: index as u32,
                    usage_pct: usage_of(name),
                    clock_mhz: clock_of(name),
                })
                .collect(),
            temperature_c: chip.temperature_c,
            temperature_max_c: self.cpu_max_c.or(more.and_then(|more| more.cpu_max_c)),
            power_w: chip.power_w,
            driver: chip.state,
        }
    }

    fn disks(&self) -> Vec<DiskSample> {
        let idle = self.query.values(self.disk_idle);
        let read = self.query.values(self.disk_read);
        let write = self.query.values(self.disk_write);
        instances(&[&idle, &read, &write])
            .into_iter()
            .map(|name| DiskSample {
                active_pct: idle.get(&name).map(|v| (100.0 - v).clamp(0.0, 100.0)),
                read_bytes_per_s: read.get(&name).copied(),
                write_bytes_per_s: write.get(&name).copied(),
                health: disk_number(&name).and_then(|disk| self.disk_link.health(disk)),
                name,
            })
            .collect()
    }

    fn networks(&self) -> Vec<NetworkSample> {
        let received = self.query.values(self.net_received);
        let sent = self.query.values(self.net_sent);
        instances(&[&received, &sent])
            .into_iter()
            .map(|name| NetworkSample {
                received_bytes_per_s: received.get(&name).copied(),
                sent_bytes_per_s: sent.get(&name).copied(),
                name,
            })
            .collect()
    }
}

fn needs_service(cpu: CpuDriverState, board: BoardState) -> bool {
    cpu == CpuDriverState::NeedsService || board == BoardState::NeedsService
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// O Windows nomeia cada thread como `grupo,número`. Os totais ficam de fora.
fn thread_index(name: &str) -> Option<(u32, u32)> {
    let (group, number) = name.split_once(',')?;
    Some((group.parse().ok()?, number.parse().ok()?))
}

/// O Windows nomeia cada disco como `número letras`.
fn disk_number(name: &str) -> Option<u32> {
    name.split(' ').next()?.parse().ok()
}

fn instances(counters: &[&BTreeMap<String, f64>]) -> Vec<String> {
    let mut names: Vec<_> = counters
        .iter()
        .flat_map(|c| c.keys())
        .filter(|n| *n != TOTAL)
        .cloned()
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_are_not_threads() {
        assert_eq!(thread_index("0,11"), Some((0, 11)));
        assert_eq!(thread_index("0,_Total"), None);
        assert_eq!(thread_index("_Total"), None);
    }

    #[test]
    fn disks_are_known_by_number() {
        assert_eq!(disk_number("0 C: D:"), Some(0));
        assert_eq!(disk_number("12"), Some(12));
        assert_eq!(disk_number(TOTAL), None);
    }

    #[test]
    fn instances_merge_without_total() {
        let a = BTreeMap::from([("0 C:".to_string(), 1.0), (TOTAL.to_string(), 1.0)]);
        let b = BTreeMap::from([("0 C:".to_string(), 1.0), ("1 D:".to_string(), 1.0)]);
        assert_eq!(instances(&[&a, &b]), ["0 C:", "1 D:"]);
    }

    /// Lê os sensores de verdade deste PC.
    #[test]
    fn real_sample_is_plausible() {
        let mut sampler = Sampler::new(None).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let s = sampler.sample().unwrap();
        assert!((0.0..=100.0).contains(&s.cpu.usage_pct.unwrap()));
        assert!((200.0..8000.0).contains(&s.cpu.clock_mhz.unwrap()));
        assert_eq!(
            s.cpu.threads.len(),
            std::thread::available_parallelism().unwrap().get()
        );
        assert!(s.memory.used_bytes > 0 && s.memory.used_bytes < s.memory.total_bytes);
        assert!(!s.disks.is_empty());
        assert!(s.disks.iter().all(|disk| disk.health.is_some()));
    }
}
