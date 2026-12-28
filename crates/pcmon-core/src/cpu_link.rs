//! Leva a temperatura do processador do serviço até o app. O driver fica aberto apenas enquanto
//! algum app está conectado.

use std::fs::File;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::cpu_driver::CpuDriver;
use crate::link::{self, number, put};
use crate::model::CpuDriverState;

const PIPE: &str = r"\\.\pipe\CoolheadSensores";
const INTERVAL: Duration = Duration::from_secs(1);
/// Uma leitura mais velha que isto não é mais "agora".
const FRESH: Duration = Duration::from_secs(4);

/// O serviço e o app podem ser de versões diferentes: este formato não pode mudar.
const MESSAGE_BYTES: usize = 17;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub state: CpuDriverState,
    pub temperature_c: Option<f64>,
    pub power_w: Option<f64>,
}

impl Reading {
    fn encode(self) -> Vec<u8> {
        let mut bytes = vec![match self.state {
            CpuDriverState::Ready => 1,
            CpuDriverState::NotInstalled => 2,
            CpuDriverState::NeedsService => 3,
            CpuDriverState::UnsupportedCpu => 4,
            CpuDriverState::Failed => 5,
        }];
        put(&mut bytes, self.temperature_c);
        put(&mut bytes, self.power_w);
        bytes
    }

    fn decode(bytes: &[u8; MESSAGE_BYTES]) -> Option<Self> {
        Some(Self {
            state: match bytes[0] {
                1 => CpuDriverState::Ready,
                2 => CpuDriverState::NotInstalled,
                3 => CpuDriverState::NeedsService,
                4 => CpuDriverState::UnsupportedCpu,
                5 => CpuDriverState::Failed,
                _ => return None,
            },
            temperature_c: number(bytes, 1),
            power_w: number(bytes, 9),
        })
    }
}

/// Lado do serviço.
pub fn serve() -> std::io::Result<()> {
    link::serve(PIPE, MESSAGE_BYTES as u32 * 4, |pipe| {
        let mut driver = CpuDriver::open();
        driver.power_w();
        send(pipe, || Reading {
            state: driver.state(),
            temperature_c: driver.temperature_c(),
            power_w: driver.power_w(),
        })
    })
}

/// Manda uma leitura por intervalo até o app sair.
fn send(mut pipe: &File, mut read: impl FnMut() -> Reading) -> std::io::Result<()> {
    loop {
        // A primeira leitura também espera: o consumo é a média entre duas.
        std::thread::sleep(INTERVAL);
        pipe.write_all(&read().encode())?;
    }
}

type Latest = Mutex<Option<(Instant, Reading)>>;

/// Lado do app. Tenta de novo sozinho, então a leitura aparece logo que o serviço é ligado.
pub struct CpuLink(Arc<Latest>);

impl CpuLink {
    pub fn new() -> Self {
        Self::to(PIPE)
    }

    fn to(name: &'static str) -> Self {
        let latest = Arc::new(Latest::default());
        let shared = Arc::downgrade(&latest);
        std::thread::spawn(move || {
            while shared.strong_count() > 0 {
                receive(name, &shared);
                std::thread::sleep(link::RETRY);
            }
        });
        Self(latest)
    }

    pub fn latest(&self) -> Option<Reading> {
        let (at, reading) = (*self.0.lock().unwrap())?;
        (at.elapsed() < FRESH).then_some(reading)
    }
}

/// Volta quando o serviço para ou quando ninguém mais quer as leituras.
fn receive(name: &str, shared: &Weak<Latest>) {
    let Ok(mut pipe) = link::connect(name) else {
        return;
    };
    let mut bytes = [0; MESSAGE_BYTES];
    while pipe.read_exact(&mut bytes).is_ok() {
        let (Some(latest), Some(reading)) = (shared.upgrade(), Reading::decode(&bytes)) else {
            return;
        };
        *latest.lock().unwrap() = Some((Instant::now(), reading));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_survive_the_trip() {
        let reading = Reading {
            state: CpuDriverState::Ready,
            temperature_c: Some(63.5),
            power_w: None,
        };
        let bytes: [u8; MESSAGE_BYTES] = reading.encode().try_into().unwrap();
        assert_eq!(Reading::decode(&bytes), Some(reading));
        assert_eq!(Reading::decode(&[0; MESSAGE_BYTES]), None);
    }

    #[test]
    fn app_reads_the_service_and_reconnects() {
        const NAME: &str = r"\\.\pipe\CoolheadTeste";
        let wait_for = |link: &CpuLink, expected: Option<f64>| {
            let start = Instant::now();
            while link.latest().and_then(|r| r.temperature_c) != expected {
                assert!(start.elapsed() < Duration::from_secs(10), "{expected:?}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        // O app abre antes do serviço existir.
        let link = CpuLink::to(NAME);
        assert_eq!(link.latest(), None);
        let turns = Mutex::new(vec![60.0, 50.0]);
        // Depois de duas leituras o serviço "cai" e volta, e na terceira vez fica mudo.
        link::serve(NAME, 64, move |mut pipe| {
            let Some(temperature) = turns.lock().unwrap().pop() else {
                std::thread::sleep(Duration::from_secs(60));
                return Ok(());
            };
            for _ in 0..2 {
                std::thread::sleep(INTERVAL);
                let reading = Reading {
                    state: CpuDriverState::Ready,
                    temperature_c: Some(temperature),
                    power_w: None,
                };
                pipe.write_all(&reading.encode())?;
            }
            Ok(())
        })
        .unwrap();
        wait_for(&link, Some(50.0));
        wait_for(&link, Some(60.0));
        wait_for(&link, None);
    }
}
