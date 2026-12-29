//! Testes de desempenho do Coolhead: processador, placa de vídeo, memória e disco.
//!
//! As cargas são nossas. Os pontos só servem para comparar um teste do Coolhead com outro, e só
//! entre testes da mesma [`VERSION`].

mod cpu;
mod disk;
mod gpu;
mod memory;
mod probe;
mod runner;
mod store;
mod vram;

use serde::{Deserialize, Serialize};

pub use gpu::is_steady;
pub use probe::Phase;
pub use runner::{Bench, Durations, QueueItem, RunEnd, RunView, Sensor, View};
pub use store::{BenchStore, Outcome};
pub use vram::{VramCheck, check_vram};

/// Suba ao mudar qualquer carga, a duração ou o compilador: o resultado deixa de ser comparável.
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Cpu,
    Gpu,
    Memory,
    Disk,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum Score {
    Cpu {
        all_points: f64,
        one_points: f64,
    },
    Gpu {
        points: f64,
        average_fps: f64,
        low_1pct_fps: Option<f64>,
    },
    Memory {
        read_gb_s: f64,
        latency_ns: f64,
    },
    Disk {
        read_mb_s: f64,
        write_mb_s: f64,
    },
}

impl Score {
    pub fn part(&self) -> Part {
        match self {
            Self::Cpu { .. } => Part::Cpu,
            Self::Gpu { .. } => Part::Gpu,
            Self::Memory { .. } => Part::Memory,
            Self::Disk { .. } => Part::Disk,
        }
    }
}
