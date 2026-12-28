//! Processador: contas com e sem vírgula, ordenação e busca de repetições.

use std::hint::black_box;
use std::time::Duration;

use anyhow::Result;

use crate::Score;
use crate::probe::{Phase, Probe, throughput};

const NUMBERS: usize = 16 * 1024;
const SIDE: usize = 96;
const TEXT: usize = 48 * 1024;
/// Pontos por rodada a cada segundo. Só escolhe o tamanho do número na tela.
const SCALE: f64 = 0.75;

pub fn run(probe: &Probe, one: Duration, all: Duration) -> Result<Score> {
    let threads = std::thread::available_parallelism()?.get();
    let expected = Work::new().round();
    let round = |work: &mut Work| (work.round() == expected).then_some(1);
    let measure = |phase, threads, duration: Duration| {
        let times = (duration / 10, duration);
        throughput(probe, phase, threads, times, SCALE, |_| Work::new(), round)
    };
    let one_points = measure(Phase::OneCore, 1, one)?;
    let all_points = measure(Phase::AllCores, threads, all)?;
    Ok(Score::Cpu {
        all_points,
        one_points,
    })
}

struct Work {
    numbers: Vec<u32>,
    a: Vec<f32>,
    b: Vec<f32>,
    product: Vec<f32>,
    text: Vec<u8>,
    seen: Vec<u32>,
}

impl Work {
    fn new() -> Self {
        let mut random = Random(0x9E37_79B9);
        let mut matrix = || {
            (0..SIDE * SIDE)
                .map(|_| random.next() as f32 / 4e9)
                .collect()
        };
        let (a, b) = (matrix(), matrix());
        Self {
            numbers: vec![0; NUMBERS],
            a,
            b,
            product: vec![0.0; SIDE * SIDE],
            // Poucas letras, para haver repetição como num texto.
            text: (0..TEXT).map(|_| (random.next() >> 29) as u8).collect(),
            seen: vec![0; 4096],
        }
    }

    /// Sempre a mesma conta, então o resultado tem de ser sempre igual.
    fn round(&mut self) -> u64 {
        [self.sort(), self.multiply(), fractal(), self.find_repeats()]
            .into_iter()
            .fold(0, |sum: u64, part| {
                sum.rotate_left(17) ^ black_box(part).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            })
    }

    fn sort(&mut self) -> u64 {
        let mut random = Random(0x1234_5678);
        self.numbers.fill_with(|| random.next());
        self.numbers.sort_unstable();
        let sample = self.numbers.iter().step_by(97);
        sample.fold(0, |sum, n| sum.rotate_left(5) ^ u64::from(*n))
    }

    fn multiply(&mut self) -> u64 {
        self.product.fill(0.0);
        for (row, out) in self
            .product
            .as_chunks_mut::<SIDE>()
            .0
            .iter_mut()
            .enumerate()
        {
            for (factor, line) in self.a[row * SIDE..][..SIDE]
                .iter()
                .zip(self.b.as_chunks::<SIDE>().0)
            {
                for (out, value) in out.iter_mut().zip(line) {
                    *out += factor * value;
                }
            }
        }
        u64::from(self.product.iter().sum::<f32>().to_bits())
    }

    /// Procura trechos que já apareceram, como um compactador faz.
    fn find_repeats(&mut self) -> u64 {
        self.seen.fill(0);
        let (mut at, mut found) = (0, 0u64);
        while at + 4 <= TEXT {
            let word = u32::from_le_bytes(self.text[at..at + 4].try_into().unwrap());
            let slot = &mut self.seen[(word.wrapping_mul(2_654_435_761) >> 20) as usize];
            let before = std::mem::replace(slot, at as u32) as usize;
            let equal = self.text[before..at]
                .iter()
                .zip(&self.text[at..])
                .take(64)
                .take_while(|(a, b)| a == b)
                .count();
            if equal >= 4 {
                found = found.wrapping_mul(31) + (at - before) as u64;
                at += equal;
            } else {
                at += 1;
            }
        }
        found
    }
}

fn fractal() -> u64 {
    let mut total = 0;
    for y in 0..56 {
        for x in 0..56 {
            let (cr, ci) = (f64::from(x) / 22.0 - 2.0, f64::from(y) / 22.0 - 1.25);
            let (mut r, mut i, mut steps) = (0.0f64, 0.0f64, 0u64);
            while r * r + i * i < 4.0 && steps < 200 {
                (r, i) = (r * r - i * i + cr, 2.0 * r * i + ci);
                steps += 1;
            }
            total += steps;
        }
    }
    total
}

/// Xorshift: rápido e sempre com a mesma sequência.
pub struct Random(pub u32);

impl Random {
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_round_gives_the_same_answer() {
        let mut work = Work::new();
        let first = work.round();
        assert_eq!(work.round(), first);
        assert_eq!(Work::new().round(), first);
        assert_ne!(work.find_repeats(), 0);
    }

    #[test]
    fn short_run_scores() {
        let short = Duration::from_millis(150);
        let Score::Cpu {
            all_points,
            one_points,
        } = run(&Probe::default(), short, short).unwrap()
        else {
            panic!()
        };
        assert!(one_points > 0.0 && all_points > 0.0);
    }
}
