//! Limite de energia e teto de clock da placa NVIDIA, pela NVML.
//! Os dois só baixam o que a placa pode usar e somem quando o PC reinicia.

use anyhow::{Context, Result, ensure};
use nvml_wrapper::enum_wrappers::device::Clock;
use nvml_wrapper::enums::device::GpuLockedClocksSetting;
use nvml_wrapper::{Device, Nvml};
use serde::Serialize;
use windows_registry::LOCAL_MACHINE;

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
    fn contains(&self, value: u32) -> bool {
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
    fn lock(&mut self, min: u32, max: u32) -> Result<()>;
    fn unlock(&mut self) -> Result<()>;
}

/// Aplica e confere. Se algo falhar, devolve a placa ao que era antes de dar o erro.
pub fn apply(card: &mut dyn Card, power_mw: Option<u32>, clock_mhz: Option<u32>) -> Result<()> {
    // Confere tudo antes de mexer em qualquer coisa.
    let before = power_mw.map(|_| card.power()).transpose()?;
    if let (Some(mw), Some(power)) = (power_mw, &before) {
        let range = power_range(power).context("a placa não tem faixa de energia")?;
        ensure!(range.contains(mw), "energia fora dos limites do Coolhead");
        ensure!(mw < power.now, "o limite de energia já é menor que isso");
    }
    let clocks = clock_mhz.map(|_| card.clocks()).transpose()?;
    if let (Some(mhz), Some(clocks)) = (clock_mhz, &clocks) {
        let range = clock_range(clocks).context("a placa não tem faixa de clock")?;
        ensure!(range.contains(mhz), "clock fora dos limites do Coolhead");
        ensure!(card.ceiling().is_none(), "já existe um teto de clock");
    }

    let result = (|| {
        if let Some(mw) = power_mw {
            card.set_power(mw)?;
            ensure!(card.power()?.now == mw, "a placa não ficou com o limite");
        }
        if let (Some(mhz), Some(clocks)) = (clock_mhz, clocks) {
            let locked = card.lock(clocks.lowest, mhz);
            if locked.is_err() {
                let _ = card.unlock();
            }
            locked?;
        }
        Ok(())
    })();
    if let (Err(_), Some(power)) = (&result, before) {
        let _ = card.set_power(power.now);
    }
    result
}

/// Devolve a placa ao valor de antes, dentro do que o driver aceita.
pub fn undo(card: &mut dyn Card, power_mw: Option<u32>, clock: bool) -> Result<()> {
    // Uma falha não impede a outra volta.
    let unlocked = if clock { card.unlock() } else { Ok(()) };
    if let Some(mw) = power_mw {
        let power = card.power()?;
        ensure!(
            (power.min..=power.max).contains(&mw),
            "energia fora dos limites da placa"
        );
        card.set_power(mw)?;
        ensure!(card.power()?.now == mw, "a placa não voltou ao limite");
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
        let memory = device.supported_memory_clocks()?;
        let memory = memory.into_iter().max().context("sem clock de memória")?;
        let graphics = device.supported_graphics_clocks(memory)?;
        Ok(Clocks {
            // A lista do driver pode vir com zeros no fim.
            lowest: (graphics.into_iter().filter(|mhz| *mhz > 0).min()).context("sem clock")?,
            highest: device.max_clock_info(Clock::Graphics)?,
        })
    }

    fn ceiling(&self) -> Option<u32> {
        LOCAL_MACHINE.open(NOTE_KEY).ok()?.get_u32(NOTE_VALUE).ok()
    }

    fn lock(&mut self, min_clock_mhz: u32, max_clock_mhz: u32) -> Result<()> {
        // A anotação vem antes: se o programa cair aqui, o app ainda sabe o que desfazer.
        LOCAL_MACHINE
            .options()
            .create()
            .write()
            .volatile()
            .open(NOTE_KEY)?
            .set_u32(NOTE_VALUE, max_clock_mhz)?;
        Ok(self
            .device()?
            .set_gpu_locked_clocks(GpuLockedClocksSetting::Numeric {
                min_clock_mhz,
                max_clock_mhz,
            })?)
    }

    fn unlock(&mut self) -> Result<()> {
        self.device()?.reset_gpu_locked_clocks()?;
        if self.ceiling().is_some() {
            LOCAL_MACHINE.remove_tree(NOTE_KEY)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use anyhow::bail;

    /// Uma RTX 4060 de mentira.
    #[derive(Debug, Clone, PartialEq)]
    pub struct FakeCard {
        pub power: Power,
        pub ceiling: Option<u32>,
        pub writes: Vec<String>,
        pub ignores_power: bool,
        pub refuses_lock: bool,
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
            }
        }
    }

    impl Card for FakeCard {
        fn power(&self) -> Result<Power> {
            Ok(self.power)
        }
        fn set_power(&mut self, mw: u32) -> Result<()> {
            self.writes.push(format!("energia {mw}"));
            if !self.ignores_power {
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
        fn lock(&mut self, min: u32, max: u32) -> Result<()> {
            self.writes.push(format!("teto {min} a {max}"));
            // Como na placa real, a anotação fica mesmo se o driver recusar.
            self.ceiling = Some(max);
            if self.refuses_lock {
                bail!("o driver recusou");
            }
            Ok(())
        }
        fn unlock(&mut self) -> Result<()> {
            self.writes.push("livre".into());
            self.ceiling = None;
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
        assert!(apply(&mut card, Some(100_000), Some(2790)).is_err());
        assert_eq!((card.power.now, card.ceiling), (115_000, None));

        let mut card = FakeCard {
            ignores_power: true,
            ..Default::default()
        };
        assert!(apply(&mut card, Some(100_000), Some(2790)).is_err());
        assert_eq!((card.power.now, card.ceiling), (115_000, None));
    }

    /// Só lê.
    #[test]
    fn reads_the_real_card_if_there_is_one() {
        let Some(card) = Nvidia::open() else { return };
        println!("{:?} {:?} {:?}", card.name(), card.power(), card.clocks());
        println!("teto {:?}", card.ceiling());
    }
}
