//! Junta uma leitura de todos os sensores.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use sysinfo::System;

use crate::cpu_driver::CpuDriver;
use crate::fps::FpsReader;
use crate::gpu::GpuReader;
use crate::model::{
    CpuSample, DiskSample, FpsState, MemorySample, NetworkSample, Snapshot, ThreadSample,
};
use crate::pdh::{Counter, Query};

const TOTAL: &str = "_Total";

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
    fps: Result<FpsReader, FpsState>,
}

impl Sampler {
    /// Já faz a primeira coleta. Espere cerca de 1 s antes de chamar [`Sampler::sample`],
    /// porque uso e velocidade são médias entre duas coletas.
    ///
    /// `presentmon` é o caminho do PresentMon; sem ele, o FPS fica desligado.
    pub fn new(presentmon: Option<&Path>) -> Result<Self> {
        let query = Query::new()?;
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
            cpu_driver: CpuDriver::open(),
            fps: presentmon.map_or(Err(FpsState::Off), |exe| {
                FpsReader::start(exe).map_err(|_| FpsState::Failed)
            }),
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
        Ok(Snapshot {
            timestamp_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            cpu: self.cpu(),
            memory: MemorySample {
                total_bytes: self.system.total_memory(),
                used_bytes: self.system.used_memory(),
                available_bytes: self.system.available_memory(),
            },
            gpus: self.gpu.sample(),
            disks: self.disks(),
            networks: self.networks(),
            fps_state,
            fps,
        })
    }

    fn cpu(&mut self) -> CpuSample {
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
            temperature_c: self.cpu_driver.temperature_c(),
            power_w: self.cpu_driver.power_w(),
            driver: self.cpu_driver.state(),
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

/// O Windows nomeia cada thread como `grupo,número`. Os totais ficam de fora.
fn thread_index(name: &str) -> Option<(u32, u32)> {
    let (group, number) = name.split_once(',')?;
    Some((group.parse().ok()?, number.parse().ok()?))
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
    }
}
