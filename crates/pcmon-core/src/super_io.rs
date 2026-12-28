// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/.
// Tabelas de chips e endereços adaptadas do LibreHardwareMonitor.
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.

//! O chip de sensores da placa-mãe (Super I/O): ventoinhas, temperaturas e a tensão de 3,3 V.
//!
//! Só leitura. Para ler, o chip exige escolher antes o que se quer, e isso é a única coisa
//! escrita: a senha de entrada e saída da configuração, a parte do chip, o endereço a ler e a
//! página dele, que volta ao que era. Nada muda em ventoinha, tensão ou proteção. Se a placa-mãe
//! trava o chip, ele fica travado, e a leitura diz isso.
//!
//! Só entram chips reconhecidos pelo número. O chip não sabe o que está ligado em cada entrada
//! (cada placa-mãe liga de um jeito), então os nomes são genéricos.

use anyhow::{Result, ensure};

use crate::model::{BoardReading, BoardSample, BoardState};

/// Os dois endereços em que um chip destes pode estar.
const SLOTS: [u16; 2] = [0x2E, 0x4E];

const DEVICE_SELECT: u8 = 0x07;
const CHIP_ID: u8 = 0x20;
const CHIP_REVISION: u8 = 0x21;
const BASE_ADDRESS: u8 = 0x60;
/// Nos Nuvoton novos, este bit diz que a placa-mãe travou o acesso.
const NUVOTON_LOCK: u8 = 0x28;
const NUVOTON_LOCK_BIT: u8 = 0x10;

const NUVOTON_MONITOR: u8 = 0x0B;
const NUVOTON_BANK: u8 = 0x4E;
const NUVOTON_VENDOR: u16 = 0x5CA3;
/// Página livre nos chips NCT668x: quem lê pega a página e devolve.
const PAGE_FREE: u8 = 0xFF;

const ITE_MONITOR: u8 = 0x04;
const ITE_BANK: u8 = 0x06;

/// Pulsos por minuto que um contador vê: é a conta dos dois fabricantes.
const FAN_CLOCK: f64 = 1.35e6;
const FAN_MAX_RPM: f64 = 25_000.0;

/// As portas do chip. No PC é o módulo LpcIO do PawnIO, e nos testes um chip de mentira.
pub trait Ports {
    fn select_slot(&self, slot: usize) -> Result<()>;
    /// Libera os endereços que o próprio chip informa. Só funciona na configuração aberta.
    fn find_bars(&self) -> Result<()>;
    fn read(&self, port: u16) -> Result<u8>;
    fn write(&self, port: u16, value: u8) -> Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// NCT6771F e NCT6776F: o chip já entrega o giro pronto. Leva o maior valor do contador.
    Nct677x { counter_max: u16 },
    /// Do NCT6779D em diante.
    Nct679x,
    /// NCT6683D, NCT6686D e NCT6687D.
    Nct668x,
    Ite {
        /// O sexto contador fica em outro endereço.
        other_sixth: bool,
        has_banks: bool,
        /// A entrada 7 é o 3,3 V de espera, com divisor dentro do chip.
        standby: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Chip {
    name: &'static str,
    family: Family,
    temperatures: usize,
    fans: usize,
}

const fn chip(name: &'static str, family: Family, temperatures: usize, fans: usize) -> Chip {
    Chip {
        name,
        family,
        temperatures,
        fans,
    }
}

fn nuvoton(id: u8, revision: u8) -> Option<Chip> {
    use Family::*;
    Some(match (id, revision) {
        (0xB4, 0x70..=0x7F) => chip(
            "Nuvoton NCT6771F",
            Nct677x {
                counter_max: 0xFFFF,
            },
            2,
            4,
        ),
        (0xC3, 0x30..=0x3F) => chip(
            "Nuvoton NCT6776F",
            Nct677x {
                counter_max: 0x1FFF,
            },
            2,
            5,
        ),
        (0xC5, 0x60..=0x6F) => chip("Nuvoton NCT6779D", Nct679x, 2, 5),
        (0xC7, 0x32) => chip("Nuvoton NCT6683D", Nct668x, 7, 8),
        (0xC8, 0x03) => chip("Nuvoton NCT6791D", Nct679x, 2, 6),
        (0xC9, 0x11) => chip("Nuvoton NCT6792D", Nct679x, 2, 6),
        (0xC9, 0x13) => chip("Nuvoton NCT6792D-A", Nct679x, 2, 6),
        (0xD1, 0x21) => chip("Nuvoton NCT6793D", Nct679x, 2, 6),
        (0xD3, 0x52) => chip("Nuvoton NCT6795D", Nct679x, 2, 6),
        (0xD4, 0x23) => chip("Nuvoton NCT6796D", Nct679x, 2, 6),
        (0xD4, 0x2A) => chip("Nuvoton NCT6796D-R", Nct679x, 2, 7),
        (0xD4, 0x51) => chip("Nuvoton NCT6797D", Nct679x, 2, 7),
        (0xD4, 0x2B) => chip("Nuvoton NCT6798D", Nct679x, 2, 7),
        (0xD4, 0x40 | 0x41) => chip("Nuvoton NCT6686D", Nct668x, 7, 8),
        (0xD5, 0x92) => chip("Nuvoton NCT6687D", Nct668x, 7, 8),
        (0xD8, 0x02) => chip("Nuvoton NCT6799D", Nct679x, 2, 7),
        (0xD8, 0x06) => chip("Nuvoton NCT6701D", Nct679x, 2, 7),
        _ => return None,
    })
}

/// Ficam de fora os modelos antigos (até o IT8721), que só contam o giro direito depois de uma
/// configuração, e o Coolhead não configura.
fn ite(id: u16) -> Option<Chip> {
    let of = |standby| Family::Ite {
        other_sixth: false,
        has_banks: false,
        standby,
    };
    let banked = |other_sixth| Family::Ite {
        other_sixth,
        has_banks: true,
        standby: false,
    };
    Some(match id {
        0x8613 => chip("ITE IT8613E", of(false), 4, 5),
        0x8620 => chip("ITE IT8620E", of(true), 3, 5),
        0x8628 => chip("ITE IT8628E", of(true), 6, 6),
        0x8655 => chip("ITE IT8655E", banked(false), 6, 3),
        0x8665 => chip("ITE IT8665E", banked(true), 6, 6),
        0x8686 => chip("ITE IT8686E", of(false), 6, 6),
        0x8688 => chip("ITE IT8688E", of(false), 6, 6),
        0x8689 => chip("ITE IT8689E", banked(false), 6, 6),
        0x8696 => chip("ITE IT8696E", banked(false), 6, 6),
        0x8728 => chip("ITE IT8728F", of(true), 3, 5),
        0x8771 => chip("ITE IT8771E", of(true), 3, 3),
        0x8772 => chip("ITE IT8772E", of(true), 3, 3),
        0x8790 => chip("ITE IT8790E", of(true), 3, 3),
        0x8733 => chip("ITE IT8792E", of(false), 3, 3),
        0x8695 => chip("ITE IT87952E", of(false), 3, 3),
        _ => return None,
    })
}

/// Um chip reconhecido, pronto para ler.
#[derive(Debug)]
pub struct SuperIo {
    chip: Chip,
    base: u16,
    locked: bool,
    /// Quais ventoinhas já giraram. Uma entrada vazia e uma ventoinha parada são iguais para o
    /// chip, então só aparece a que girou alguma vez.
    spun: Vec<bool>,
}

/// O que foi encontrado ao procurar.
#[derive(Debug)]
pub enum Found {
    Chip(SuperIo),
    Unknown,
}

/// Procura o chip. Chame com a trava da placa-mãe.
pub fn detect(ports: &impl Ports) -> Result<Found> {
    for (slot, port) in SLOTS.into_iter().enumerate() {
        ports.select_slot(slot)?;
        let config = Config { ports, port };
        if let Some(found) = config.find_nuvoton()? {
            return Ok(Found::Chip(found));
        }
        // No segundo endereço, a senha dos ITE é outra e pode mexer com o primeiro chip.
        if slot == 0
            && let Some(found) = config.find_ite()?
        {
            return Ok(Found::Chip(found));
        }
    }
    Ok(Found::Unknown)
}

struct Config<'a, P> {
    ports: &'a P,
    port: u16,
}

impl<P: Ports> Config<'_, P> {
    fn key(&self, keys: &[u8]) -> Result<()> {
        keys.iter()
            .try_for_each(|key| self.ports.write(self.port, *key))
    }

    fn byte(&self, register: u8) -> Result<u8> {
        self.ports.write(self.port, register)?;
        self.ports.read(self.port + 1)
    }

    fn word(&self, register: u8) -> Result<u16> {
        Ok(u16::from_be_bytes([
            self.byte(register)?,
            self.byte(register + 1)?,
        ]))
    }

    /// Escolhe a parte de sensores e devolve o endereço dela.
    fn monitor(&self, device: u8) -> Result<u16> {
        self.ports.find_bars()?;
        self.ports.write(self.port, DEVICE_SELECT)?;
        self.ports.write(self.port + 1, device)?;
        let address = self.word(BASE_ADDRESS)?;
        ensure!(address == self.word(BASE_ADDRESS)?, "endereço instável");
        let address = if address & 7 == 5 {
            address & 0xFFF8
        } else {
            address
        };
        ensure!(
            address >= 0x100 && address & 0xF007 == 0,
            "endereço inválido"
        );
        Ok(address)
    }

    fn find_nuvoton(&self) -> Result<Option<SuperIo>> {
        self.key(&[0x87, 0x87])?;
        let found = self.read_nuvoton();
        // Sai da configuração mesmo se algo falhou no meio.
        let closed = self.key(&[0xAA]);
        let found = found?;
        closed?;
        Ok(found)
    }

    fn read_nuvoton(&self) -> Result<Option<SuperIo>> {
        let Some(chip) = nuvoton(self.byte(CHIP_ID)?, self.byte(CHIP_REVISION)?) else {
            return Ok(None);
        };
        let base = self.monitor(NUVOTON_MONITOR)?;
        let locked =
            chip.family == Family::Nct679x && self.byte(NUVOTON_LOCK)? & NUVOTON_LOCK_BIT != 0;
        Ok(Some(SuperIo::new(chip, base, locked)))
    }

    fn find_ite(&self) -> Result<Option<SuperIo>> {
        self.key(&[0x87, 0x01, 0x55, 0x55])?;
        let id = self.word(CHIP_ID)?;
        let Some(chip) = ite(id) else {
            // Sem resposta, não há configuração para fechar.
            if id != 0 && id != 0xFFFF {
                self.close_ite()?;
            }
            return Ok(None);
        };
        let base = self.monitor(ITE_MONITOR);
        let closed = self.close_ite();
        let base = base?;
        closed?;
        Ok(Some(SuperIo::new(chip, base, false)))
    }

    fn close_ite(&self) -> Result<()> {
        self.ports.write(self.port, 0x02)?;
        self.ports.write(self.port + 1, 0x02)
    }
}

/// Os números de uma leitura, ainda sem nome.
#[derive(Default)]
struct Raw {
    temperatures: Vec<Option<f64>>,
    fans: Vec<Option<f64>>,
    main_3v3: Option<f64>,
    standby_3v3: Option<f64>,
}

impl SuperIo {
    fn new(chip: Chip, base: u16, locked: bool) -> Self {
        Self {
            chip,
            base,
            locked,
            spun: vec![false; chip.fans],
        }
    }

    /// Chame com a trava da placa-mãe.
    pub fn sample(&mut self, ports: &impl Ports) -> BoardSample {
        let monitor = Monitor {
            ports,
            base: self.base,
        };
        let raw = match self.chip.family {
            Family::Nct677x { counter_max } => monitor.banked(|| monitor.nct677x(counter_max)),
            Family::Nct679x => monitor.banked(|| monitor.nct679x(self.chip.fans)),
            Family::Nct668x => monitor.nct668x(self.chip.fans, self.chip.temperatures),
            Family::Ite { .. } => monitor.ite(&self.chip),
        };
        let chip = Some(self.chip.name.to_string());
        let Ok(raw) = raw else {
            return BoardSample {
                state: if self.locked {
                    BoardState::Locked
                } else {
                    BoardState::Failed
                },
                chip,
                ..Default::default()
            };
        };
        BoardSample {
            state: BoardState::Ready,
            chip,
            temperatures: numbered("Sensor", raw.temperatures.into_iter().map(temperature)),
            fans: self.fans(raw.fans),
            voltages: [
                ("3,3 V", raw.main_3v3),
                ("3,3 V em espera", raw.standby_3v3),
            ]
            .into_iter()
            // Longe de 3,3 V o PC nem ligaria: é leitura errada.
            .filter_map(|(name, volts)| {
                let volts = volts.filter(|volts| (2.5..=4.0).contains(volts))?;
                Some(BoardReading {
                    name: name.to_string(),
                    value: Some(volts),
                })
            })
            .collect(),
        }
    }

    fn fans(&mut self, fans: Vec<Option<f64>>) -> Vec<BoardReading> {
        fans.into_iter()
            .zip(&mut self.spun)
            .enumerate()
            .filter_map(|(index, (rpm, spun))| {
                let rpm = rpm.filter(|rpm| (0.0..=FAN_MAX_RPM).contains(rpm));
                *spun |= rpm.is_some_and(|rpm| rpm > 0.0);
                spun.then(|| BoardReading {
                    name: format!("Ventoinha {}", index + 1),
                    value: rpm.map(f64::round),
                })
            })
            .collect()
    }
}

/// Fora desta faixa é uma entrada sem sensor.
fn temperature(value: Option<f64>) -> Option<f64> {
    value.filter(|value| (1.0..=125.0).contains(value))
}

/// O número é o da entrada do chip, então não muda quando outra entrada some.
fn numbered(name: &str, values: impl Iterator<Item = Option<f64>>) -> Vec<BoardReading> {
    values
        .enumerate()
        .filter(|(_, value)| value.is_some())
        .map(|(index, value)| BoardReading {
            name: format!("{name} {}", index + 1),
            value,
        })
        .collect()
}

struct Monitor<'a, P> {
    ports: &'a P,
    base: u16,
}

impl<P: Ports> Monitor<'_, P> {
    fn byte(&self, register: u8) -> Result<u8> {
        self.ports.write(self.base + 5, register)?;
        self.ports.read(self.base + 6)
    }

    fn select_bank(&self, bank: u8) -> Result<()> {
        self.ports.write(self.base + 5, NUVOTON_BANK)?;
        self.ports.write(self.base + 6, bank)
    }

    /// Lê e devolve a página que estava escolhida.
    fn banked(&self, read: impl FnOnce() -> Result<Raw>) -> Result<Raw> {
        let before = self.byte(NUVOTON_BANK)?;
        let raw = self.is_nuvoton().and_then(|()| read());
        self.select_bank(before)?;
        raw
    }

    /// Um chip travado ou dormindo responde tudo igual, e 0xFF viraria uma ventoinha parada.
    fn is_nuvoton(&self) -> Result<()> {
        // O fabricante fica em duas metades, escolhidas por um bit da página.
        self.select_bank(0x80)?;
        let high = self.byte(0x4F)?;
        self.select_bank(0)?;
        let low = self.byte(0x4F)?;
        ensure!(
            u16::from_be_bytes([high, low]) == NUVOTON_VENDOR,
            "o chip não respondeu"
        );
        Ok(())
    }

    /// A página vem na metade de cima do endereço.
    fn nuvoton(&self, register: u16) -> Result<u8> {
        let [bank, index] = register.to_be_bytes();
        self.select_bank(bank)?;
        self.byte(index)
    }

    /// 8 mV por passo, com um divisor de 2 dentro do chip.
    fn internal_3v3(&self, register: u16) -> Result<Option<f64>> {
        Ok(Some(f64::from(self.nuvoton(register)?) * 0.016))
    }

    fn nct679x(&self, fans: usize) -> Result<Raw> {
        const FANS: [u16; 7] = [0x4B0, 0x4B2, 0x4B4, 0x4B6, 0x4B8, 0x4BA, 0x4CC];
        Ok(Raw {
            temperatures: vec![
                signed(self.nuvoton(0x490)?).into(),
                signed(self.nuvoton(0x491)?).into(),
            ],
            fans: FANS[..fans]
                .iter()
                .map(|register| {
                    let high = u16::from(self.nuvoton(*register)?);
                    let low = u16::from(self.nuvoton(register + 1)?);
                    Ok(match high << 5 | low & 0x1F {
                        // Contador cheio: nenhum pulso.
                        0x1FFF => Some(0.0),
                        ..0x15 => None,
                        count => Some(FAN_CLOCK / f64::from(count)),
                    })
                })
                .collect::<Result<_>>()?,
            main_3v3: self.internal_3v3(0x483)?,
            standby_3v3: self.internal_3v3(0x487)?,
        })
    }

    fn nct677x(&self, counter_max: u16) -> Result<Raw> {
        /// Onde está o valor e onde está escrito de qual entrada ele veio.
        const TEMPERATURES: [(u16, u16); 6] = [
            (0x027, 0x621),
            (0x073, 0x100),
            (0x075, 0x200),
            (0x077, 0x300),
            (0x150, 0x622),
            (0x250, 0x623),
        ];
        let mut temperatures = vec![None; 2];
        for (value, source) in TEMPERATURES {
            let input = usize::from(self.nuvoton(source)? & 0x1F);
            // 1 é a entrada da placa-mãe e 2 a do processador. As outras não são sensores dela.
            if (1..=2).contains(&input) && temperatures[input - 1].is_none() {
                temperatures[input - 1] = Some(signed(self.nuvoton(value)?));
            }
        }
        let slowest = FAN_CLOCK / f64::from(counter_max);
        let fans = if counter_max == 0xFFFF { 4 } else { 5 };
        Ok(Raw {
            temperatures,
            fans: (0..fans)
                .map(|fan| {
                    let high = self.nuvoton(0x656 + 2 * fan)?;
                    let low = self.nuvoton(0x657 + 2 * fan)?;
                    let rpm = f64::from(u16::from_be_bytes([high, low]));
                    Ok(Some(if rpm > slowest { rpm } else { 0.0 }))
                })
                .collect::<Result<_>>()?,
            main_3v3: self.internal_3v3(0x023)?,
            standby_3v3: self.internal_3v3(0x550)?,
        })
    }

    fn nct668x(&self, fans: usize, temperatures: usize) -> Result<Raw> {
        Ok(Raw {
            temperatures: (0..temperatures as u16)
                .map(|sensor| {
                    let [whole, half] = self.paged_pair(0x100 + 2 * sensor)?;
                    Ok(Some(signed(whole) + 0.5 * f64::from(half >> 7)))
                })
                .collect::<Result<_>>()?,
            fans: (0..fans as u16)
                .map(|fan| {
                    let rpm = u16::from_be_bytes(self.paged_pair(0x140 + 2 * fan)?);
                    // 0xFFFF passa do máximo e vira "sem leitura".
                    Ok(Some(f64::from(rpm)))
                })
                .collect::<Result<_>>()?,
            ..Default::default()
        })
    }

    fn paged_pair(&self, register: u16) -> Result<[u8; 2]> {
        Ok([self.paged(register)?, self.paged(register + 1)?])
    }

    /// A própria placa-mãe usa este chip: pega a página só se ela estiver livre, e devolve.
    fn paged(&self, register: u16) -> Result<u8> {
        let page = self.base + 4;
        let mut tries = 0;
        while self.ports.read(page)? != PAGE_FREE {
            tries += 1;
            ensure!(tries < 10, "o chip está ocupado");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let [bank, index] = register.to_be_bytes();
        self.ports.write(page, bank)?;
        let value = self.byte(index);
        self.ports.write(page, PAGE_FREE)?;
        value
    }

    fn ite(&self, chip: &Chip) -> Result<Raw> {
        let Family::Ite {
            other_sixth,
            has_banks,
            standby,
        } = chip.family
        else {
            unreachable!("só chamada para chips ITE");
        };
        ensure!(
            matches!(self.byte(0x58)?, 0x90 | 0x7F),
            "o chip não respondeu"
        );
        // Em outra página os mesmos endereços têm outros números.
        ensure!(
            !has_banks || self.byte(ITE_BANK)? & 0x60 == 0,
            "outra página escolhida"
        );
        let low = [0x0D, 0x0E, 0x0F, 0x80, 0x82, 0x4C];
        let high = [0x18, 0x19, 0x1A, 0x81, 0x83, 0x4D];
        let enabled = self.byte(0x0C)?;
        let sixth = if other_sixth {
            self.byte(0x0B)? & 1 << 3 != 0
        } else {
            enabled & 1 << 2 != 0
        };
        Ok(Raw {
            temperatures: (0..chip.temperatures as u8)
                .map(|sensor| Ok(Some(signed(self.byte(0x29 + sensor)?))))
                .collect::<Result<_>>()?,
            fans: (0..chip.fans)
                .map(|fan| {
                    let on = match fan {
                        3 => enabled & 1 << 4 != 0,
                        4 => enabled & 1 << 5 != 0,
                        5 => sixth,
                        _ => true,
                    };
                    let (low, high) = if fan == 5 && other_sixth {
                        (0x93, 0x94)
                    } else {
                        (low[fan], high[fan])
                    };
                    if !on {
                        return Ok(None);
                    }
                    let low = self.byte(low)?;
                    Ok(match u16::from_be_bytes([self.byte(high)?, low]) {
                        0xFFFF => Some(0.0),
                        ..0x40 => None,
                        count => Some(FAN_CLOCK / (f64::from(count) * 2.0)),
                    })
                })
                .collect::<Result<_>>()?,
            main_3v3: None,
            // 12 mV por passo, com um divisor de 2 dentro do chip.
            standby_3v3: if standby {
                Some(f64::from(self.byte(0x27)?) * 0.024)
            } else {
                None
            },
        })
    }
}

fn signed(byte: u8) -> f64 {
    f64::from(byte as i8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    const BASE: u16 = 0x290;

    /// Imita o chip e reclama de qualquer escrita que não seja só escolher o que ler.
    #[derive(Default)]
    struct FakeChip {
        /// Endereço do chip e a senha que ele aceita.
        port: u16,
        password: Vec<u8>,
        config: HashMap<u8, u8>,
        /// Página e endereço.
        registers: HashMap<(u8, u8), u8>,
        paged: bool,
        /// Endereço travado pela placa-mãe: não responde.
        dead: bool,
        busy: bool,
        state: RefCell<State>,
    }

    #[derive(Default)]
    struct State {
        slot: usize,
        keys: Vec<u8>,
        open: bool,
        config_index: u8,
        index: u8,
        bank: u8,
        page: Option<u8>,
        bars: bool,
    }

    impl FakeChip {
        fn new(port: u16, password: &[u8], config: &[(u8, u8)]) -> Self {
            Self {
                port,
                password: password.to_vec(),
                config: config
                    .iter()
                    .copied()
                    .chain([(0x60, 0x02), (0x61, 0x90)])
                    .collect(),
                ..Default::default()
            }
        }

        fn nuvoton(id: u8, revision: u8, registers: &[(u16, u8)]) -> Self {
            let mut chip = Self::new(0x2E, &[0x87, 0x87], &[(0x20, id), (0x21, revision)]);
            chip.registers = [(0x804F, 0x5C), (0x004F, 0xA3)]
                .iter()
                .chain(registers)
                .map(|(register, value)| {
                    let [bank, index] = register.to_be_bytes();
                    ((bank, index), *value)
                })
                .collect();
            chip.state.borrow_mut().bank = 3;
            chip
        }

        fn ite(id: u16, registers: &[(u8, u8)]) -> Self {
            let [high, low] = id.to_be_bytes();
            let mut chip = Self::new(
                0x2E,
                &[0x87, 0x01, 0x55, 0x55],
                &[(0x20, high), (0x21, low)],
            );
            chip.registers = [(0x58, 0x90)]
                .iter()
                .chain(registers)
                .map(|(index, value)| ((0, *index), *value))
                .collect();
            chip
        }

        fn found(&self) -> SuperIo {
            let Found::Chip(chip) = detect(self).unwrap() else {
                panic!("o chip deveria ser reconhecido");
            };
            assert!(!self.state.borrow().open, "a configuração ficou aberta");
            chip
        }
    }

    impl Ports for FakeChip {
        fn select_slot(&self, slot: usize) -> Result<()> {
            let mut state = self.state.borrow_mut();
            state.slot = slot;
            state.bars = false;
            Ok(())
        }

        fn find_bars(&self) -> Result<()> {
            let mut state = self.state.borrow_mut();
            ensure!(state.open, "configuração fechada");
            state.bars = true;
            Ok(())
        }

        fn read(&self, port: u16) -> Result<u8> {
            let state = self.state.borrow();
            if port < 0x100 {
                assert_eq!(port, SLOTS[state.slot] + 1);
                let answers = state.open && port == self.port + 1;
                let value = self.config.get(&state.config_index);
                return Ok(value.copied().filter(|_| answers).unwrap_or(0xFF));
            }
            ensure!(state.bars, "porta não liberada");
            if self.dead {
                return Ok(0xFF);
            }
            Ok(match port - BASE {
                4 if self.busy => 0x01,
                4 => state.page.unwrap_or(PAGE_FREE),
                6 if !self.paged && state.index == NUVOTON_BANK => state.bank,
                6 => {
                    let bank = state.page.unwrap_or(state.bank);
                    let value = self.registers.get(&(bank, state.index));
                    value.copied().unwrap_or(0)
                }
                other => panic!("leitura inesperada em {other}"),
            })
        }

        fn write(&self, port: u16, value: u8) -> Result<()> {
            let mut state = self.state.borrow_mut();
            if port < 0x100 {
                if port == SLOTS[state.slot] {
                    state.config_index = value;
                    if port == self.port {
                        state.keys.push(value);
                        if state.keys.ends_with(&self.password) {
                            state.open = true;
                        } else if value == 0xAA && self.password.len() == 2 {
                            state.open = false;
                        }
                    }
                    return Ok(());
                }
                let close = state.config_index == 0x02 && value == 0x02;
                assert!(
                    close || state.config_index == DEVICE_SELECT,
                    "escrita proibida na configuração: {:#x}",
                    state.config_index
                );
                if close && port == self.port + 1 {
                    state.open = false;
                }
                return Ok(());
            }
            ensure!(state.bars, "porta não liberada");
            match port - BASE {
                4 => {
                    assert!(self.paged);
                    state.page = (value != PAGE_FREE).then_some(value);
                }
                5 => state.index = value,
                6 => {
                    assert!(
                        !self.paged && self.password.len() == 2 && state.index == NUVOTON_BANK,
                        "escrita proibida no registrador {:#x}",
                        state.index
                    );
                    state.bank = value;
                }
                other => panic!("escrita inesperada em {other}"),
            }
            Ok(())
        }
    }

    fn list(readings: &[BoardReading]) -> Vec<(&str, Option<f64>)> {
        readings
            .iter()
            .map(|r| (r.name.as_str(), r.value))
            .collect()
    }

    /// 1200 RPM no contador de 13 bits: 1125.
    const FAN_1200: [(u16, u8); 2] = [(0x4B2, 35), (0x4B3, 5)];

    fn nct6798(extra: &[(u16, u8)]) -> FakeChip {
        let mut registers = vec![
            (0x490, 38),
            (0x491, 0x80), // -128: sem sensor
            (0x4B0, 0xFF),
            (0x4B1, 0x1F),
            (0x483, 208),
            (0x487, 206),
        ];
        registers.extend(FAN_1200);
        registers.extend(extra);
        FakeChip::nuvoton(0xD4, 0x2B, &registers)
    }

    #[test]
    fn nuvoton_shows_only_what_exists() {
        let ports = nct6798(&[]);
        let sample = ports.found().sample(&ports);
        assert_eq!(sample.state, BoardState::Ready);
        assert_eq!(sample.chip.as_deref(), Some("Nuvoton NCT6798D"));
        assert_eq!(list(&sample.temperatures), [("Sensor 1", Some(38.0))]);
        // A 1 nunca girou, e as outras têm um contador impossível.
        assert_eq!(list(&sample.fans), [("Ventoinha 2", Some(1200.0))]);
        let volts: Vec<_> = sample.voltages.iter().map(|v| v.value.unwrap()).collect();
        assert_eq!(sample.voltages[1].name, "3,3 V em espera");
        assert!((volts[0] - 3.328).abs() < 1e-9 && (volts[1] - 3.296).abs() < 1e-9);
        // A página que estava escolhida voltou.
        assert_eq!(ports.state.borrow().bank, 3);
    }

    #[test]
    fn a_fan_that_stops_is_zero_and_a_bad_count_is_missing() {
        let mut ports = nct6798(&[]);
        let mut chip = ports.found();
        chip.sample(&ports);
        let mut fan_with = |high, low| {
            ports.registers.insert((0x04, 0xB2), high);
            ports.registers.insert((0x04, 0xB3), low);
            chip.sample(&ports).fans[0].value
        };
        assert_eq!(fan_with(0xFF, 0x1F), Some(0.0));
        assert_eq!(fan_with(0, 3), None);
        // 40 mil RPM.
        assert_eq!(fan_with(1, 2), None);
        assert_eq!(fan_with(35, 5), Some(1200.0));
    }

    #[test]
    fn a_locked_or_silent_chip_gives_a_reason_and_no_numbers() {
        for (lock, state) in [(0x10, BoardState::Locked), (0, BoardState::Failed)] {
            let mut ports = nct6798(&[]);
            ports.config.insert(NUVOTON_LOCK, lock);
            ports.dead = true;
            let sample = ports.found().sample(&ports);
            assert_eq!(sample.state, state);
            assert!(sample.fans.is_empty() && sample.temperatures.is_empty());
            assert!(sample.voltages.is_empty());
        }
    }

    #[test]
    fn older_nuvoton_names_the_source_of_each_temperature() {
        let ports = FakeChip::nuvoton(
            0xC3,
            0x33,
            &[
                (0x027, 41),
                (0x621, 1),
                (0x073, 90),
                (0x100, 12), // outra origem: não é um sensor da placa
                (0x075, 55),
                (0x200, 2),
                (0x656, 0x03),
                (0x657, 0xE8),
                (0x659, 100), // abaixo do que o contador alcança
            ],
        );
        let sample = ports.found().sample(&ports);
        assert_eq!(
            list(&sample.temperatures),
            [("Sensor 1", Some(41.0)), ("Sensor 2", Some(55.0))]
        );
        assert_eq!(list(&sample.fans), [("Ventoinha 1", Some(1000.0))]);
        assert!(sample.voltages.is_empty());
    }

    #[test]
    fn paged_chip_is_released_and_never_taken_when_busy() {
        let mut ports = FakeChip::nuvoton(
            0xD5,
            0x92,
            &[(0x100, 47), (0x101, 0x80), (0x142, 0x05), (0x143, 0xDC)],
        );
        ports.paged = true;
        let mut chip = ports.found();
        let sample = chip.sample(&ports);
        assert_eq!(list(&sample.temperatures), [("Sensor 1", Some(47.5))]);
        assert_eq!(list(&sample.fans), [("Ventoinha 2", Some(1500.0))]);
        assert!(sample.voltages.is_empty());
        assert_eq!(ports.state.borrow().page, None);

        ports.busy = true;
        assert_eq!(chip.sample(&ports).state, BoardState::Failed);
        assert_eq!(ports.state.borrow().page, None);
    }

    const ITE_REGISTERS: [(u8, u8); 9] = [
        (0x0C, 1 << 5),
        (0x29, 35),
        (0x2A, 0x80),
        (0x0D, 0x5E),
        (0x18, 0x01),
        (0x80, 0x5E), // ventoinha 4, desligada em 0x0C
        (0x81, 0x01),
        (0x82, 0xFF),
        (0x83, 0xFF),
    ];

    #[test]
    fn ite_chip_is_read() {
        let mut ports = FakeChip::ite(0x8628, &ITE_REGISTERS);
        ports.registers.insert((0, 0x27), 138);
        let sample = ports.found().sample(&ports);
        assert_eq!(sample.chip.as_deref(), Some("ITE IT8628E"));
        assert_eq!(list(&sample.temperatures), [("Sensor 1", Some(35.0))]);
        assert_eq!(list(&sample.fans), [("Ventoinha 1", Some(1929.0))]);
        assert_eq!(sample.voltages.len(), 1);
        assert_eq!(sample.voltages[0].name, "3,3 V em espera");
    }

    #[test]
    fn ite_without_a_documented_divider_has_no_voltage() {
        let mut ports = FakeChip::ite(0x8689, &ITE_REGISTERS);
        ports.registers.insert((0, 0x27), 138);
        let mut chip = ports.found();
        assert!(chip.sample(&ports).voltages.is_empty());
        // Outro programa deixou outra página escolhida: os números seriam de outra coisa.
        ports.registers.insert((0, ITE_BANK), 0x40);
        let sample = chip.sample(&ports);
        assert_eq!(sample.state, BoardState::Failed);
        assert!(sample.fans.is_empty());
    }

    #[test]
    fn second_address_is_also_searched() {
        let mut ports = nct6798(&[]);
        ports.port = 0x4E;
        assert_eq!(ports.found().chip.name, "Nuvoton NCT6798D");
    }

    #[test]
    fn unknown_chips_are_left_alone() {
        for ports in [
            FakeChip::nuvoton(0xD4, 0x99, &[]),
            FakeChip::ite(0x8712, &[]),
            FakeChip::default(),
        ] {
            assert!(matches!(detect(&ports), Ok(Found::Unknown)));
            assert!(!ports.state.borrow().open);
            assert!(!ports.state.borrow().bars);
        }
    }

    #[test]
    fn a_bad_address_closes_the_configuration() {
        for (high, low) in [(0, 0), (0xFF, 0xFF), (0x02, 0x93)] {
            for mut ports in [nct6798(&[]), FakeChip::ite(0x8628, &[])] {
                ports.config.insert(0x60, high);
                ports.config.insert(0x61, low);
                assert!(detect(&ports).is_err());
                assert!(!ports.state.borrow().open);
            }
        }
    }
}
