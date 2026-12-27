//! Leva a temperatura do processador do serviço até o app, que roda sem administrador.
//!
//! O canal só tem um sentido: o app nunca manda nada ao serviço. O driver fica aberto apenas
//! enquanto algum app está conectado.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use windows::Win32::Foundation::{
    ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_OUTBOUND,
    SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::{HSTRING, w};

use crate::cpu_driver::CpuDriver;
use crate::model::CpuDriverState;

const PIPE: &str = r"\\.\pipe\CoolheadSensores";
/// Quantos apps podem ler ao mesmo tempo.
const CLIENTS: u32 = 4;
const INTERVAL: Duration = Duration::from_secs(1);
/// Uma leitura mais velha que isto não é mais "agora".
const FRESH: Duration = Duration::from_secs(4);
const RETRY: Duration = Duration::from_secs(2);

const MESSAGE_BYTES: usize = 17;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub state: CpuDriverState,
    pub temperature_c: Option<f64>,
    pub power_w: Option<f64>,
}

impl Reading {
    fn encode(self) -> [u8; MESSAGE_BYTES] {
        let mut bytes = [0; MESSAGE_BYTES];
        bytes[0] = match self.state {
            CpuDriverState::Ready => 1,
            CpuDriverState::NotInstalled => 2,
            CpuDriverState::NeedsService => 3,
            CpuDriverState::UnsupportedCpu => 4,
            CpuDriverState::Failed => 5,
        };
        bytes[1..9].copy_from_slice(&self.temperature_c.unwrap_or(f64::NAN).to_le_bytes());
        bytes[9..].copy_from_slice(&self.power_w.unwrap_or(f64::NAN).to_le_bytes());
        bytes
    }

    fn decode(bytes: [u8; MESSAGE_BYTES]) -> Option<Self> {
        let number = |from: usize| {
            let value = f64::from_le_bytes(bytes[from..from + 8].try_into().ok()?);
            value.is_finite().then_some(value)
        };
        Some(Self {
            state: match bytes[0] {
                1 => CpuDriverState::Ready,
                2 => CpuDriverState::NotInstalled,
                3 => CpuDriverState::NeedsService,
                4 => CpuDriverState::UnsupportedCpu,
                5 => CpuDriverState::Failed,
                _ => return None,
            },
            temperature_c: number(1),
            power_w: number(9),
        })
    }
}

/// Lado do serviço. Fica atendendo até o processo acabar; só volta se não conseguir abrir o canal.
pub fn serve_cpu_sensors() -> Result<()> {
    let first = create_pipe(PIPE, true)?;
    let mut pipes = vec![first];
    for _ in 1..CLIENTS {
        pipes.push(create_pipe(PIPE, false)?);
    }
    std::thread::scope(|scope| {
        for pipe in pipes {
            scope.spawn(move || {
                loop {
                    serve_one(&pipe, || {
                        let mut driver = CpuDriver::open();
                        driver.power_w();
                        move || Reading {
                            state: driver.state(),
                            temperature_c: driver.temperature_c(),
                            power_w: driver.power_w(),
                        }
                    });
                }
            });
        }
    });
    Ok(())
}

/// Espera um app, abre o sensor e manda uma leitura por intervalo até o app sair.
fn serve_one<R: FnMut() -> Reading>(pipe: &File, open: impl FnOnce() -> R) {
    let handle = HANDLE(pipe.as_raw_handle());
    // SAFETY: o canal vive durante toda a função e foi aberto em modo síncrono.
    let connected = unsafe { ConnectNamedPipe(handle, None) };
    if connected.is_err_and(|error| error.code() != ERROR_PIPE_CONNECTED.to_hresult()) {
        std::thread::sleep(INTERVAL);
    } else {
        let mut read = open();
        loop {
            // A primeira leitura também espera: o consumo é a média entre duas.
            std::thread::sleep(INTERVAL);
            let mut out = pipe;
            if out.write_all(&read().encode()).is_err() {
                break;
            }
        }
    }
    // SAFETY: idem.
    let _ = unsafe { DisconnectNamedPipe(handle) };
}

fn create_pipe(name: &str, first: bool) -> Result<File> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` é alocado pelo Windows, usado só na criação e liberado em seguida. O
    // handle devolvido é novo e só nosso.
    unsafe {
        // O serviço controla; quem está usando o PC só lê.
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;GA;;;SY)(A;;GR;;;IU)"),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // Na primeira, falha se outro programa já estiver usando o nome.
        let only_first = if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            FILE_FLAGS_AND_ATTRIBUTES(0)
        };
        let handle = CreateNamedPipeW(
            &HSTRING::from(name),
            PIPE_ACCESS_OUTBOUND | only_first,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            CLIENTS,
            MESSAGE_BYTES as u32 * 4,
            0,
            0,
            Some(&raw const security),
        );
        let error = windows::core::Error::from_thread();
        LocalFree(Some(HLOCAL(descriptor.0.cast::<c_void>())));
        if handle == INVALID_HANDLE_VALUE {
            bail!("abrir o canal dos sensores: {error}");
        }
        Ok(OwnedHandle::from_raw_handle(handle.0).into())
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
                std::thread::sleep(RETRY);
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
    // Se outro programa se passar pelo serviço, não ganha os direitos deste app.
    let Ok(mut pipe) = OpenOptions::new()
        .read(true)
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(name)
    else {
        return;
    };
    let mut bytes = [0; MESSAGE_BYTES];
    while pipe.read_exact(&mut bytes).is_ok() {
        let (Some(latest), Some(reading)) = (shared.upgrade(), Reading::decode(bytes)) else {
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
        assert_eq!(Reading::decode(reading.encode()), Some(reading));
        assert_eq!(Reading::decode([0; MESSAGE_BYTES]), None);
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
        let pipe = create_pipe(NAME, true).unwrap();
        assert!(create_pipe(NAME, true).is_err());
        std::thread::spawn(move || {
            for temperature in [50.0, 60.0] {
                let mut left = 2;
                // Depois de duas leituras o sensor "cai", como num serviço reiniciado.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    serve_one(&pipe, || {
                        move || {
                            assert!(left > 0, "fim da simulação");
                            left -= 1;
                            Reading {
                                state: CpuDriverState::Ready,
                                temperature_c: Some(temperature),
                                power_w: None,
                            }
                        }
                    });
                }));
                // SAFETY: o canal ainda está aberto.
                let _ = unsafe { DisconnectNamedPipe(HANDLE(pipe.as_raw_handle())) };
            }
        });
        wait_for(&link, Some(50.0));
        wait_for(&link, Some(60.0));
        wait_for(&link, None);
    }
}
