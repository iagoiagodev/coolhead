//! Limite de energia e teto de clock da placa NVIDIA, pela NVML.
//! Os dois só baixam o que a placa pode usar e somem quando o PC reinicia.

use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use nvml_wrapper::enum_wrappers::device::Clock;
use nvml_wrapper::enums::device::GpuLockedClocksSetting;
use nvml_wrapper::{Device, Nvml};
use serde::Serialize;
use windows_registry::LOCAL_MACHINE;

use crate::Answer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Power {
    pub now: u32,
    pub factory: u32,
    pub min: u32,
    pub max: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clocks {
    pub lowest: u32,
    pub highest: u32,
}

/// Faixa que a pessoa pode escolher, mais estreita que a do driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Range {
    pub min: u32,
    pub max: u32,
    pub step: u32,
    pub suggested: u32,
}

impl Range {
    pub(crate) fn contains(&self, value: u32) -> bool {
        (self.min..=self.max).contains(&value) && (value - self.min).is_multiple_of(self.step)
    }
}

/// De 80% do valor de fábrica até um passo abaixo dele. `None` se não sobra faixa.
pub fn power_range(power: &Power) -> Option<Range> {
    const STEP: u32 = 5000;
    let floor = (power.min + STEP).max(power.factory / 10 * 8);
    let min = floor.next_multiple_of(STEP);
    let max = (power.factory.min(power.max) - 1) / STEP * STEP;
    let suggested = (power.factory / 100 * 88 / STEP * STEP).clamp(min, max.max(min));
    (min <= max).then_some(Range {
        min,
        max,
        step: STEP,
        suggested,
    })
}

/// De 70% a 90% do clock máximo da placa.
pub fn clock_range(clocks: &Clocks) -> Option<Range> {
    const STEP: u32 = 15;
    let min = (clocks.highest / 10 * 7).next_multiple_of(STEP);
    let max = clocks.highest / 10 * 9 / STEP * STEP;
    (clocks.lowest < min && min <= max).then_some(Range {
        min,
        max,
        step: STEP,
        suggested: max,
    })
}

/// A placa, ou uma de mentira nos testes.
pub trait Card {
    fn power(&self) -> Result<Power>;
    fn set_power(&mut self, mw: u32) -> Result<()>;
    fn clocks(&self) -> Result<Clocks>;
    /// O teto que o Coolhead pôs. O driver não informa o teto em uso.
    fn ceiling(&self) -> Option<u32>;
    /// Anota o teto que o Coolhead pôs, ou apaga a anotação.
    fn note(&mut self, ceiling: Option<u32>) -> Result<()>;
    fn lock(&mut self, min: u32, max: u32) -> Result<()>;
    fn unlock(&mut self) -> Result<()>;
}

/// Quanto esperar a placa mostrar o limite pedido. Uma RTX 4060 levou menos de 0,7 s.
const SETTLE: Duration = Duration::from_secs(2);

/// Troca o limite de energia e relê até a placa mostrar o valor novo.
fn change_power(card: &mut dyn Card, mw: u32) -> Result<()> {
    card.set_power(mw)?;
    let start = Instant::now();
    while !card.power().is_ok_and(|power| power.now == mw) {
        ensure!(start.elapsed() < SETTLE, "a placa não ficou com o limite");
        sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Tira o teto e só depois a anotação: enquanto houver teto, o app sabe que tem o que desfazer.
fn free_clock(card: &mut dyn Card) -> Result<(), Answer> {
    card.unlock().map_err(|_| Answer::ClockRefused)?;
    card.note(None).map_err(|_| Answer::NoteFailed)
}

fn check_power(power: &Power, mw: u32) -> Result<()> {
    let range = power_range(power).context("a placa não tem faixa de energia")?;
    ensure!(range.contains(mw), "energia fora dos limites do Coolhead");
    ensure!(mw < power.now, "o limite de energia já é menor que isso");
    Ok(())
}

fn check_clock(card: &dyn Card, mhz: u32) -> Result<Clocks> {
    let clocks = card.clocks()?;
    let range = clock_range(&clocks).context("a placa não tem faixa de clock")?;
    ensure!(range.contains(mhz), "clock fora dos limites do Coolhead");
    ensure!(card.ceiling().is_none(), "já existe um teto de clock");
    Ok(clocks)
}

/// Aplica e confere. Se algo falhar, devolve a placa ao que era e diz em qual parte foi.
pub fn apply(
    card: &mut dyn Card,
    power_mw: Option<u32>,
    clock_mhz: Option<u32>,
) -> Result<(), Answer> {
    // Confere tudo antes de mexer em qualquer coisa.
    let mut before = None;
    if let Some(mw) = power_mw {
        let power = card.power().map_err(|_| Answer::PowerRefused)?;
        check_power(&power, mw).map_err(|_| Answer::PowerRefused)?;
        before = Some(power.now);
    }
    let clocks = match clock_mhz {
        Some(mhz) => Some(check_clock(card, mhz).map_err(|_| Answer::ClockRefused)?),
        None => None,
    };

    let result = (|| {
        if let Some(mw) = power_mw {
            change_power(card, mw).map_err(|_| Answer::PowerRefused)?;
        }
        if let (Some(mhz), Some(clocks)) = (clock_mhz, clocks) {
            // A anotação vem antes: se o programa cair aqui, o app ainda sabe o que desfazer.
            card.note(Some(mhz)).map_err(|_| Answer::NoteFailed)?;
            if card.lock(clocks.lowest, mhz).is_err() {
                let _ = free_clock(card);
                return Err(Answer::ClockRefused);
            }
        }
        Ok(())
    })();
    if let (Err(_), Some(mw)) = (&result, before) {
        let _ = change_power(card, mw);
    }
    result
}

/// Devolve a placa ao valor de antes, dentro do que o driver aceita.
pub fn undo(card: &mut dyn Card, power_mw: Option<u32>, clock: bool) -> Result<(), Answer> {
    // Uma falha não impede a outra volta.
    let unlocked = if clock { free_clock(card) } else { Ok(()) };
    if let Some(mw) = power_mw {
        let power = card.power().map_err(|_| Answer::PowerRefused)?;
        if !(power.min..=power.max).contains(&mw) {
            return Err(Answer::PowerRefused);
        }
        change_power(card, mw).map_err(|_| Answer::PowerRefused)?;
    }
    unlocked
}

/// Chave que o Windows apaga sozinho quando o PC reinicia, junto com o teto da placa.
const NOTE_KEY: &str = r"SOFTWARE\CoolheadPlaca";
const NOTE_VALUE: &str = "TetoClock";

/// A primeira placa NVIDIA do PC.
pub struct Nvidia(Nvml);

impl Nvidia {
    pub fn open() -> Option<Self> {
        let nvml = Nvml::init().ok()?;
        nvml.device_by_index(0).ok()?;
        Some(Self(nvml))
    }

    fn device(&self) -> Result<Device<'_>> {
        Ok(self.0.device_by_index(0)?)
    }

    /// Só lê. Com mais de uma, não daria para saber qual a pessoa quer mudar.
    pub fn is_only(&self) -> bool {
        self.0.device_count().is_ok_and(|count| count == 1)
    }

    /// Só lê a velocidade de agora, em MHz.
    pub fn clock(&self) -> Result<u32> {
        Ok(self.device()?.clock_info(Clock::Graphics)?)
    }

    pub fn name(&self) -> Option<String> {
        self.device().ok()?.name().ok()
    }
}

impl Card for Nvidia {
    fn power(&self) -> Result<Power> {
        let device = self.device()?;
        let limits = device.power_management_limit_constraints()?;
        Ok(Power {
            now: device.power_management_limit()?,
            factory: device.power_management_limit_default()?,
            min: limits.min_limit,
            max: limits.max_limit,
        })
    }

    fn set_power(&mut self, mw: u32) -> Result<()> {
        Ok(self.device()?.set_power_management_limit(mw)?)
    }

    fn clocks(&self) -> Result<Clocks> {
        let device = self.device()?;
        // Não usa `supported_graphics_clocks`: com mais de 128 clocks, a nvml-wrapper 0.13 devolve
        // só zeros, sem erro. Uma RTX 4060 tem 194.
        let states = device.supported_performance_states()?;
        let lowest = states
            .into_iter()
            .filter_map(|state| device.min_max_clock_of_pstate(Clock::Graphics, state).ok())
            .map(|(min, _)| min)
            .filter(|mhz| *mhz > 0)
            .min();
        Ok(Clocks {
            lowest: lowest.context("sem clock")?,
            highest: device.max_clock_info(Clock::Graphics)?,
        })
    }

    fn ceiling(&self) -> Option<u32> {
        LOCAL_MACHINE.open(NOTE_KEY).ok()?.get_u32(NOTE_VALUE).ok()
    }

    fn note(&mut self, ceiling: Option<u32>) -> Result<()> {
        if let Some(mhz) = ceiling {
            let mut options = LOCAL_MACHINE.options();
            let key = options.create().write().volatile().open(NOTE_KEY)?;
            key.set_u32(NOTE_VALUE, mhz)?;
        } else if self.ceiling().is_some() {
            LOCAL_MACHINE.remove_tree(NOTE_KEY)?;
        }
        Ok(())
    }

    fn lock(&mut self, min_clock_mhz: u32, max_clock_mhz: u32) -> Result<()> {
        Ok(self
            .device()?
            .set_gpu_locked_clocks(GpuLockedClocksSetting::Numeric {
                min_clock_mhz,
                max_clock_mhz,
            })?)
    }

    fn unlock(&mut self) -> Result<()> {
        Ok(self.device()?.reset_gpu_locked_clocks()?)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use anyhow::bail;
    use std::cell::Cell;

    /// Uma RTX 4060 de mentira.
    #[derive(Debug, Clone, PartialEq)]
    pub struct FakeCard {
        pub power: Power,
        pub ceiling: Option<u32>,
        pub writes: Vec<String>,
        pub ignores_power: bool,
        pub refuses_lock: bool,
        pub refuses_note: bool,
        /// Quantas leituras ainda mostram o limite velho depois de cada troca.
        pub slow: u32,
        /// O limite velho e quantas leituras faltam para ele sumir.
        pub stale: Cell<(u32, u32)>,
    }

    impl Default for FakeCard {
        fn default() -> Self {
            Self {
                power: Power {
                    now: 115_000,
                    factory: 115_000,
                    min: 90_000,
                    max: 115_000,
                },
                ceiling: None,
                writes: Vec::new(),
                ignores_power: false,
                refuses_lock: false,
                refuses_note: false,
                slow: 0,
                stale: Cell::new((0, 0)),
            }
        }
    }

    impl Card for FakeCard {
        fn power(&self) -> Result<Power> {
            let (old, left) = self.stale.get();
            if left == 0 {
                return Ok(self.power);
            }
            self.stale.set((old, left - 1));
            Ok(Power {
                now: old,
                ..self.power
            })
        }
        fn set_power(&mut self, mw: u32) -> Result<()> {
            self.writes.push(format!("energia {mw}"));
            if !self.ignores_power {
                self.stale.set((self.power.now, self.slow));
                self.power.now = mw;
            }
            Ok(())
        }
        fn clocks(&self) -> Result<Clocks> {
            Ok(Clocks {
                lowest: 210,
                highest: 3105,
            })
        }
        fn ceiling(&self) -> Option<u32> {
            self.ceiling
        }
        fn note(&mut self, ceiling: Option<u32>) -> Result<()> {
            if self.refuses_note {
                bail!("o Windows recusou");
            }
            self.ceiling = ceiling;
            Ok(())
        }
        fn lock(&mut self, min: u32, max: u32) -> Result<()> {
            self.writes.push(format!("teto {min} a {max}"));
            if self.refuses_lock {
                bail!("o driver recusou");
            }
            Ok(())
        }
        fn unlock(&mut self) -> Result<()> {
            self.writes.push("livre".into());
            Ok(())
        }
    }

    #[test]
    fn our_limits_are_tighter_than_the_drivers() {
        let power = FakeCard::default().power;
        let range = power_range(&power).unwrap();
        assert_eq!((range.min, range.max), (95_000, 110_000));
        assert_eq!(range.suggested, 100_000);
        let clocks = FakeCard::default().clocks().unwrap();
        let range = clock_range(&clocks).unwrap();
        assert_eq!((range.min, range.max), (2175, 2790));

        // Limite do driver acima do de fábrica: o Coolhead nunca passa do de fábrica.
        let wide = Power {
            max: 200_000,
            min: 50_000,
            ..power
        };
        let range = power_range(&wide).unwrap();
        assert_eq!((range.min, range.max), (95_000, 110_000));
        // Placa sem folga para baixar: o ajuste some.
        assert_eq!(
            power_range(&Power {
                min: 112_000,
                ..power
            }),
            None
        );
    }

    #[test]
    fn applies_and_undoes() {
        let mut card = FakeCard::default();
        apply(&mut card, Some(100_000), Some(2790)).unwrap();
        assert_eq!((card.power.now, card.ceiling), (100_000, Some(2790)));
        assert_eq!(card.writes, ["energia 100000", "teto 210 a 2790"]);
        undo(&mut card, Some(115_000), true).unwrap();
        assert_eq!((card.power.now, card.ceiling), (115_000, None));
    }

    #[test]
    fn a_value_outside_the_limits_never_reaches_the_card() {
        for (power, clock) in [
            (Some(90_000), None),
            (Some(115_000), None),
            (Some(130_000), None),
            (Some(97_500), None),
            (None, Some(3105)),
            (None, Some(2000)),
            (Some(100_000), Some(3105)),
            (Some(0), None),
            (Some(u32::MAX), None),
        ] {
            let mut card = FakeCard::default();
            assert!(apply(&mut card, power, clock).is_err());
            assert_eq!(card, FakeCard::default(), "{power:?} {clock:?}");
        }
        let mut card = FakeCard::default();
        assert!(undo(&mut card, Some(200_000), false).is_err());
        assert_eq!(card, FakeCard::default());
    }

    #[test]
    fn it_never_raises_what_someone_already_lowered() {
        let mut card = FakeCard::default();
        card.power.now = 95_000;
        assert!(apply(&mut card, Some(100_000), None).is_err());
        assert!(card.writes.is_empty());
    }

    #[test]
    fn a_failure_midway_puts_the_card_back() {
        let mut card = FakeCard {
            refuses_lock: true,
            ..Default::default()
        };
        let answer = apply(&mut card, Some(100_000), Some(2790));
        assert_eq!(answer, Err(Answer::ClockRefused));
        assert_eq!((card.power.now, card.ceiling), (115_000, None));

        let mut card = FakeCard {
            ignores_power: true,
            ..Default::default()
        };
        let answer = apply(&mut card, Some(100_000), Some(2790));
        assert_eq!(answer, Err(Answer::PowerRefused));
        assert_eq!((card.power.now, card.ceiling), (115_000, None));

        // Sem a anotação, o teto nem chega à placa.
        let mut card = FakeCard {
            refuses_note: true,
            ..Default::default()
        };
        let answer = apply(&mut card, Some(100_000), Some(2790));
        assert_eq!(answer, Err(Answer::NoteFailed));
        assert_eq!(card.writes, ["energia 100000", "energia 115000"]);
        assert_eq!((card.power.now, card.ceiling), (115_000, None));
    }

    #[test]
    fn a_slow_card_gets_time_to_answer() {
        let slow = FakeCard {
            slow: 10,
            ..Default::default()
        };
        let mut card = slow.clone();
        apply(&mut card, Some(100_000), Some(2790)).unwrap();
        assert_eq!(card.power().unwrap().now, 100_000);
        undo(&mut card, Some(115_000), true).unwrap();
        assert_eq!(card.power().unwrap().now, 115_000);
        assert_eq!(card.ceiling, None);

        // Ao falhar no meio, também espera a volta: o app lê a placa logo depois.
        let mut card = FakeCard {
            refuses_lock: true,
            ..slow
        };
        assert!(apply(&mut card, Some(100_000), Some(2790)).is_err());
        assert_eq!(card.power().unwrap().now, 115_000);
    }

    /// Só lê.
    #[test]
    fn reads_the_real_card_if_there_is_one() {
        let Some(card) = Nvidia::open() else { return };
        println!("{:?} teto {:?}", card.name(), card.ceiling());
        println!("{:?} {:?}", card.power(), card.clocks());
        let clocks = card.clocks().unwrap();
        assert!(clocks.lowest < clocks.highest, "{clocks:?}");
    }
}
