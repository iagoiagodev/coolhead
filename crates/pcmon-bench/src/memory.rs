//! Memória: leitura em sequência com todos os núcleos e tempo de resposta de um acesso solto.

use std::hint::black_box;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use sysinfo::System;

use crate::Score;
use crate::cpu::Random;
use crate::probe::{Phase, Probe, throughput};

/// Bem maior que o cache de qualquer processador comum, inclusive os de cache extra.
const SPEED_BYTES: usize = 512 << 20;
const LATENCY_BYTES: usize = 256 << 20;
const FREE_NEEDED: u64 = 1 << 30;
const PIECE: usize = (4 << 20) / size_of::<u64>();
const STEPS: u32 = 1 << 20;
/// O sorteio é dentro de cada 2 MB: assim o tempo é da memória, e não de achar a página.
const WINDOW: usize = (2 << 20) / size_of::<Line>();

#[repr(align(64))]
#[derive(Clone, Copy)]
struct Line {
    next: u32,
}

pub fn run(probe: &Probe, latency: Duration, speed: Duration) -> Result<Score> {
    let mut system = System::new()?;
    system.refresh_memory();
    if system.available_memory() < FREE_NEEDED {
        bail!("falta memória livre; feche alguns programas e tente de novo");
    }
    let latency_ns = measure_latency(probe, LATENCY_BYTES, latency)?;
    let read_gb_s = measure_speed(probe, SPEED_BYTES, speed)?;
    Ok(Score::Memory {
        read_gb_s,
        latency_ns,
    })
}

fn measure_latency(probe: &Probe, bytes: usize, duration: Duration) -> Result<f64> {
    probe.begin(Phase::Preparing);
    let lines = chain(bytes / size_of::<Line>());
    probe.begin(Phase::Latency);
    let mut at = 0;
    let mut times = Vec::new();
    let start = Instant::now();
    while times.is_empty() || start.elapsed() < duration {
        probe.check()?;
        let before = Instant::now();
        for _ in 0..STEPS {
            at = lines[at as usize].next;
        }
        black_box(at);
        let ns = before.elapsed().as_nanos() as f64 / f64::from(STEPS);
        times.push(ns);
        probe.add(ns);
    }
    times.sort_unstable_by(f64::total_cmp);
    Ok(times[times.len() / 2])
}

/// Um caminho sorteado que passa uma vez por cada linha e volta ao começo.
fn chain(count: usize) -> Vec<Line> {
    let mut random = Random(0x2545_F491);
    let mut shuffle = |items: &mut [u32]| {
        for last in (1..items.len()).rev() {
            items.swap(last, random.next() as usize % (last + 1));
        }
    };
    let mut windows: Vec<u32> = (0..count.div_ceil(WINDOW) as u32).collect();
    shuffle(&mut windows);
    let mut order = Vec::with_capacity(count);
    for window in windows {
        let from = window as usize * WINDOW;
        let begin = order.len();
        order.extend((from..(from + WINDOW).min(count)).map(|line| line as u32));
        shuffle(&mut order[begin..]);
    }
    let mut lines = vec![Line { next: 0 }; count];
    for (index, line) in order.iter().enumerate() {
        lines[*line as usize].next = order[(index + 1) % count];
    }
    lines
}

fn measure_speed(probe: &Probe, bytes: usize, duration: Duration) -> Result<f64> {
    probe.begin(Phase::Preparing);
    let threads = std::thread::available_parallelism()?.get();
    let count = bytes / size_of::<u64>() / threads;
    throughput(
        probe,
        Phase::Speed,
        threads,
        (duration / 10, duration),
        1e-9,
        // Escrever antes de ler: página nunca tocada não ocupa memória de verdade.
        |index| (vec![index as u64 + 1; count], 0),
        |(data, at)| {
            let piece = &data[*at..(*at + PIECE).min(data.len())];
            black_box(
                piece
                    .iter()
                    .fold(0u64, |sum, value| sum.wrapping_add(*value)),
            );
            *at = if *at + PIECE < data.len() {
                *at + PIECE
            } else {
                0
            };
            Some(size_of_val(piece) as u64)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_visits_every_line_once() {
        let count = WINDOW * 2 + 10;
        let lines = chain(count);
        let mut seen = vec![false; count];
        let mut at = 0;
        for _ in 0..count {
            assert!(!std::mem::replace(&mut seen[at], true));
            at = lines[at].next as usize;
        }
        assert_eq!(at, 0);
    }

    #[test]
    fn short_run_measures() {
        let probe = Probe::default();
        let short = Duration::from_millis(50);
        assert!(measure_latency(&probe, 4 << 20, short).unwrap() > 0.0);
        assert!(measure_speed(&probe, 64 << 20, short).unwrap() > 0.0);
    }
}
