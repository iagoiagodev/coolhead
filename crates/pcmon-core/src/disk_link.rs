//! Saúde dos discos. O app lê direto o que o Windows deixa; o serviço completa os discos que só
//! respondem a um administrador.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::disk_health::read_all;
use crate::link::{self, number, put};
use crate::model::{DiskHealth, DiskHealthState};

const PIPE: &str = r"\\.\pipe\CoolheadDiscos";
/// A temperatura de um disco muda devagar.
const INTERVAL: Duration = Duration::from_secs(15);
/// O serviço e o app podem ser de versões diferentes: este formato não pode mudar.
const MESSAGE_BYTES: usize = 46;
/// Fecha a lista de uma rodada.
const END: u32 = u32::MAX;

type Disks = BTreeMap<u32, DiskHealth>;

fn encode(disk: u32, health: &DiskHealth) -> Vec<u8> {
    let mut bytes = disk.to_le_bytes().to_vec();
    bytes.push(match health.state {
        DiskHealthState::Ready => 1,
        DiskHealthState::NeedsService => 2,
        DiskHealthState::NotReported => 3,
        DiskHealthState::Asleep => 4,
        DiskHealthState::Failed => 5,
    });
    bytes.push(match health.failing {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    });
    for value in [
        health.temperature_c,
        health.used_pct,
        health.spare_pct,
        // Até 2^53 o número chega exato: sobra para qualquer disco.
        health.power_on_hours.map(|hours| hours as f64),
        health.written_bytes.map(|bytes| bytes as f64),
    ] {
        put(&mut bytes, value);
    }
    bytes
}

fn decode(bytes: &[u8; MESSAGE_BYTES]) -> Option<(u32, DiskHealth)> {
    let disk = u32::from_le_bytes(bytes[..4].try_into().ok()?);
    let health = DiskHealth {
        state: match bytes[4] {
            1 => DiskHealthState::Ready,
            2 => DiskHealthState::NeedsService,
            3 => DiskHealthState::NotReported,
            4 => DiskHealthState::Asleep,
            5 => DiskHealthState::Failed,
            _ => return None,
        },
        failing: match bytes[5] {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        },
        temperature_c: number(bytes, 6),
        used_pct: number(bytes, 14),
        spare_pct: number(bytes, 22),
        power_on_hours: number(bytes, 30).map(|hours| hours as u64),
        written_bytes: number(bytes, 38).map(|bytes| bytes as u64),
    };
    Some((disk, health))
}

/// Lado do serviço. Só pergunta aos discos com um app conectado.
pub fn serve() -> std::io::Result<()> {
    serve_from(PIPE, read_all)
}

fn serve_from(
    name: &str,
    read: impl Fn() -> Vec<(u32, DiskHealth)> + Send + Sync + 'static,
) -> std::io::Result<()> {
    link::serve(name, MESSAGE_BYTES as u32 * 33, move |mut pipe| {
        loop {
            let mut bytes: Vec<u8> = read()
                .iter()
                .flat_map(|(disk, health)| encode(*disk, health))
                .collect();
            bytes.extend(encode(END, &DiskHealth::without(DiskHealthState::Ready)));
            pipe.write_all(&bytes)?;
            std::thread::sleep(INTERVAL);
        }
    })
}

/// Uma rodada do serviço.
fn receive(pipe: &mut impl Read) -> Option<Disks> {
    let mut disks = Disks::new();
    let mut bytes = [0; MESSAGE_BYTES];
    loop {
        pipe.read_exact(&mut bytes).ok()?;
        match decode(&bytes)? {
            (END, _) => return Some(disks),
            (disk, health) => disks.insert(disk, health),
        };
    }
}

/// O que o app leu sozinho, completado pelo serviço só onde faltou permissão.
fn complete(mut own: Disks, service: Option<Disks>) -> Disks {
    for (disk, health) in service.into_iter().flatten() {
        if let Some(mine) = own.get_mut(&disk)
            && mine.state == DiskHealthState::NeedsService
        {
            *mine = health;
        }
    }
    own
}

/// Lado do app. Lê em outra thread, porque um disco lento pode demorar para responder.
pub struct DiskLink(Arc<Mutex<Disks>>);

impl DiskLink {
    pub fn new() -> Self {
        Self::start(PIPE, read_all)
    }

    fn start(name: &'static str, read: fn() -> Vec<(u32, DiskHealth)>) -> Self {
        let latest = Arc::new(Mutex::new(Disks::new()));
        let shared = Arc::downgrade(&latest);
        std::thread::spawn(move || {
            while shared.strong_count() > 0 {
                let own: Disks = read().into_iter().collect();
                let missing = own
                    .values()
                    .any(|health| health.state == DiskHealthState::NeedsService);
                let service = missing
                    .then(|| receive(&mut link::connect(name).ok()?))
                    .flatten();
                // Sem o serviço, tenta de novo logo: ele pode ter acabado de ser ligado.
                let wait = if missing && service.is_none() {
                    link::RETRY
                } else {
                    INTERVAL
                };
                let Some(latest) = shared.upgrade() else {
                    return;
                };
                *latest.lock().unwrap() = complete(own, service);
                drop(latest);
                std::thread::sleep(wait);
            }
        });
        Self(latest)
    }

    /// `None` enquanto a primeira leitura não termina ou se o disco não existe mais.
    pub fn health(&self, disk: u32) -> Option<DiskHealth> {
        self.0.lock().unwrap().get(&disk).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn ready(celsius: f64) -> DiskHealth {
        DiskHealth {
            state: DiskHealthState::Ready,
            temperature_c: Some(celsius),
            failing: Some(false),
            ..Default::default()
        }
    }

    #[test]
    fn missing_values_survive_the_trip() {
        let mut health = ready(41.0);
        health.written_bytes = Some(5_000_000_000_000);
        let bytes: [u8; MESSAGE_BYTES] = encode(3, &health).try_into().unwrap();
        assert_eq!(decode(&bytes), Some((3, health)));
        assert_eq!(decode(&[0; MESSAGE_BYTES]), None);
    }

    #[test]
    fn service_fills_only_what_needed_permission() {
        const NAME: &str = r"\\.\pipe\CoolheadTesteDiscos";
        serve_from(NAME, || vec![(0, ready(70.0)), (1, ready(50.0))]).unwrap();
        let link = DiskLink::start(NAME, || {
            vec![
                (0, ready(40.0)),
                (1, DiskHealth::without(DiskHealthState::NeedsService)),
            ]
        });
        let start = Instant::now();
        while link.health(1) != Some(ready(50.0)) {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(link.health(0), Some(ready(40.0)));
        assert_eq!(link.health(2), None);
    }
}
