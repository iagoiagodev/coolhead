//! Canais locais do serviço para o app, que roda sem administrador.
//!
//! Só têm um sentido: o app nunca manda nada ao serviço. Estar conectado é o único sinal de que
//! alguém quer as leituras.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::Result;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::Duration;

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
use windows::core::{HSTRING, PCWSTR, w};

/// O serviço controla; quem está usando o PC só lê.
const RIGHTS: PCWSTR = if cfg!(test) {
    // O teste não roda como serviço: quem criou também controla.
    w!("D:P(A;;GA;;;SY)(A;;GR;;;IU)(A;;GA;;;OW)")
} else {
    w!("D:P(A;;GA;;;SY)(A;;GR;;;IU)")
};
/// Quantos apps podem ler cada canal ao mesmo tempo.
const CLIENTS: u32 = 4;
/// De quanto em quanto tempo o app procura o serviço.
pub const RETRY: Duration = Duration::from_secs(2);

/// Lado do serviço. `send` atende um app e volta quando ele sai. Já volta com o canal aberto.
pub fn serve<F>(name: &str, buffer: u32, send: F) -> Result<()>
where
    F: Fn(&File) -> Result<()> + Send + Sync + 'static,
{
    let mut pipes = vec![create(name, buffer, true)?];
    for _ in 1..CLIENTS {
        pipes.push(create(name, buffer, false)?);
    }
    let send = Arc::new(send);
    for pipe in pipes {
        let send = Arc::clone(&send);
        std::thread::spawn(move || {
            loop {
                let handle = HANDLE(pipe.as_raw_handle());
                // SAFETY: o canal vive durante todo o laço e foi aberto em modo síncrono.
                let connected = unsafe { ConnectNamedPipe(handle, None) };
                if connected.is_err_and(|error| error.code() != ERROR_PIPE_CONNECTED.to_hresult()) {
                    std::thread::sleep(RETRY);
                } else {
                    // O erro é só o app que saiu.
                    let _ = send(&pipe);
                }
                // SAFETY: idem.
                let _ = unsafe { DisconnectNamedPipe(handle) };
            }
        });
    }
    Ok(())
}

fn create(name: &str, buffer: u32, first: bool) -> Result<File> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` é alocado pelo Windows, usado só na criação e liberado em seguida. O
    // handle devolvido é novo e só nosso.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            RIGHTS,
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
            buffer,
            0,
            0,
            Some(&raw const security),
        );
        let error = windows::core::Error::from_thread();
        LocalFree(Some(HLOCAL(descriptor.0.cast::<c_void>())));
        if handle == INVALID_HANDLE_VALUE {
            return Err(error.into());
        }
        Ok(OwnedHandle::from_raw_handle(handle.0).into())
    }
}

/// Lado do app.
pub fn connect(name: &str) -> Result<File> {
    OpenOptions::new()
        .read(true)
        // Se outro programa se passar pelo serviço, não ganha os direitos deste app.
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(name)
}

pub fn put(bytes: &mut Vec<u8>, value: Option<f64>) {
    bytes.extend(value.unwrap_or(f64::NAN).to_le_bytes());
}

/// `None` quando a leitura não existe.
pub fn number(bytes: &[u8], from: usize) -> Option<f64> {
    let value = f64::from_le_bytes(bytes.get(from..from + 8)?.try_into().ok()?);
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_use_is_refused() {
        const NAME: &str = r"\\.\pipe\CoolheadTesteNome";
        let _pipe = create(NAME, 16, true).unwrap();
        assert!(create(NAME, 16, true).is_err());
        assert!(create(NAME, 16, false).is_ok());
    }
}
