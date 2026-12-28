//! Os sensores da placa-mãe, pelo módulo LpcIO do PawnIO.

use std::time::{Duration, Instant};

use anyhow::Result;
use windows::Win32::System::Power::{
    POWER_PLATFORM_ROLE_V2, PlatformRoleMobile, PlatformRoleSlate, PowerDeterminePlatformRoleEx,
};

use crate::model::{BoardReading, BoardSample, BoardState};
use crate::pawnio::{Module, SharedLock, Unavailable};
use crate::super_io::{Found, Ports, SuperIo, detect};

const MODULE: &[u8] = include_bytes!("../pawnio/LpcIO.bin");
/// Outro programa pode estar com a trava bem na hora da procura.
const RETRY: Duration = Duration::from_secs(10);

impl Ports for Module {
    fn select_slot(&self, slot: usize) -> Result<()> {
        self.run("ioctl_select_slot", &[slot as u64])
    }

    fn find_bars(&self) -> Result<()> {
        self.run("ioctl_find_bars", &[])
    }

    fn read(&self, port: u16) -> Result<u8> {
        Ok(Module::read(self, "ioctl_pio_inb", &[port.into()])? as u8)
    }

    fn write(&self, port: u16, value: u8) -> Result<()> {
        self.run("ioctl_pio_outb", &[port.into(), value.into()])
    }
}

pub struct BoardReader {
    state: BoardState,
    reader: Option<(Module, SharedLock, SuperIo)>,
    opened: Instant,
    seen: BoardSample,
}

impl BoardReader {
    pub fn open() -> Self {
        let (state, reader) = match find() {
            Ok(reader) => (BoardState::Ready, Some(reader)),
            Err(state) => (state, None),
        };
        Self {
            state,
            reader,
            opened: Instant::now(),
            seen: BoardSample::default(),
        }
    }

    pub fn state(&self) -> BoardState {
        self.state
    }

    pub fn sample(&mut self) -> BoardSample {
        if self.state == BoardState::Failed && self.opened.elapsed() > RETRY {
            let seen = std::mem::take(&mut self.seen);
            *self = Self {
                seen,
                ..Self::open()
            };
        }
        let Some((module, lock, chip)) = &mut self.reader else {
            return BoardSample::without(self.state);
        };
        // Se a trava está ocupada, esta leitura falta e a próxima tenta de novo.
        let mut sample = lock
            .with(|| chip.sample(module))
            .unwrap_or_else(|| BoardSample {
                chip: self.seen.chip.clone(),
                ..BoardSample::without(BoardState::Failed)
            });
        keep_seen(&mut self.seen, &mut sample);
        sample
    }
}

/// O sensor que já respondeu e parou continua na lista, sem número.
fn keep_seen(seen: &mut BoardSample, sample: &mut BoardSample) {
    let keep = |seen: &mut Vec<BoardReading>, now: &mut Vec<BoardReading>| {
        for old in seen.iter() {
            if !now.iter().any(|reading| reading.name == old.name) {
                now.push(BoardReading {
                    name: old.name.clone(),
                    value: None,
                });
            }
        }
        now.sort_by(|a, b| a.name.cmp(&b.name));
        seen.clone_from(now);
    };
    keep(&mut seen.temperatures, &mut sample.temperatures);
    keep(&mut seen.fans, &mut sample.fans);
    keep(&mut seen.voltages, &mut sample.voltages);
    if sample.chip.is_some() {
        seen.chip.clone_from(&sample.chip);
    }
}

fn find() -> Result<(Module, SharedLock, SuperIo), BoardState> {
    if is_portable() {
        return Err(BoardState::Portable);
    }
    let module = Module::open(MODULE).map_err(|reason| match reason {
        Unavailable::NotInstalled => BoardState::NotInstalled,
        Unavailable::NeedsAdministrator => BoardState::NeedsService,
        Unavailable::Failed => BoardState::Failed,
    })?;
    let lock = SharedLock::board().map_err(|_| BoardState::Failed)?;
    match lock.with(|| detect(&module)) {
        Some(Ok(Found::Chip(chip))) => Ok((module, lock, chip)),
        Some(Ok(Found::Unknown)) => Err(BoardState::UnknownChip),
        _ => Err(BoardState::Failed),
    }
}

/// Em notebook, quem cuida das ventoinhas é outro chip, que o Coolhead não conhece e que pode
/// usar os mesmos endereços: nem procura.
fn is_portable() -> bool {
    // SAFETY: a função não recebe ponteiros.
    let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
    role == PlatformRoleMobile || role == PlatformRoleSlate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sensor_that_stops_stays_without_a_number() {
        let fan = |number: u8, value| BoardReading {
            name: format!("Ventoinha {number}"),
            value,
        };
        let mut seen = BoardSample::default();
        let mut read = |fans| {
            let mut sample = BoardSample {
                fans,
                ..Default::default()
            };
            keep_seen(&mut seen, &mut sample);
            sample.fans
        };
        assert_eq!(read(vec![fan(2, Some(900.0))]), [fan(2, Some(900.0))]);
        assert_eq!(read(vec![]), [fan(2, None)]);
        assert_eq!(
            read(vec![fan(1, Some(700.0))]),
            [fan(1, Some(700.0)), fan(2, None)]
        );
    }

    /// Sem o driver ou sem admin, o motivo aparece e nenhum valor é inventado.
    #[test]
    fn real_board_gives_plausible_values_or_a_reason() {
        let mut board = BoardReader::open();
        let sample = board.sample();
        let readings = [&sample.temperatures, &sample.fans, &sample.voltages];
        if sample.state == BoardState::Ready {
            assert!(sample.chip.is_some());
        } else {
            assert!(readings.iter().all(|list| list.is_empty()));
        }
    }
}
