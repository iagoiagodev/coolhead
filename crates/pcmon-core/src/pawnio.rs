//! Conversa com o driver PawnIO. Cada conexão carrega um módulo oficial e assinado pelo autor
//! (ver `pawnio/ORIGEM.md`), e só as funções desse módulo podem ser chamadas.

use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use anyhow::{Result, ensure};
use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::{PCWSTR, w};

const DEVICE: &str = r"\\?\GLOBALROOT\Device\PawnIO";

const IOCTL_LOAD_BINARY: u32 = ioctl(0x821);
const IOCTL_EXECUTE: u32 = ioctl(0x841);
/// O nome da função ocupa um campo fixo antes dos parâmetros.
const NAME_BYTES: usize = 32;

/// `CTL_CODE` do Windows com METHOD_BUFFERED e FILE_ANY_ACCESS.
const fn ioctl(function: u32) -> u32 {
    (41394 << 16) | (function << 2)
}

/// Por que o driver não abriu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    NotInstalled,
    NeedsAdministrator,
    Failed,
}

/// Uma conexão com o driver, já com o módulo dela.
pub struct Module(File);

impl Module {
    pub fn open(binary: &[u8]) -> Result<Self, Unavailable> {
        let device = OpenOptions::new()
            .read(true)
            .write(true)
            .open(DEVICE)
            .map_err(|error| match error.kind() {
                ErrorKind::NotFound => Unavailable::NotInstalled,
                ErrorKind::PermissionDenied => Unavailable::NeedsAdministrator,
                _ => Unavailable::Failed,
            })?;
        control(&device, IOCTL_LOAD_BINARY, binary, &mut []).map_err(|_| Unavailable::Failed)?;
        Ok(Self(device))
    }

    /// Uma função que devolve um número.
    pub fn read(&self, function: &str, input: &[u64]) -> Result<u64> {
        let mut output = [0; 8];
        let input = request(function, input);
        let written = control(&self.0, IOCTL_EXECUTE, &input, &mut output)?;
        ensure!(written == output.len(), "resposta incompleta do driver");
        Ok(u64::from_le_bytes(output))
    }

    /// Uma função que não devolve nada.
    pub fn run(&self, function: &str, input: &[u64]) -> Result<()> {
        control(&self.0, IOCTL_EXECUTE, &request(function, input), &mut [])?;
        Ok(())
    }
}

fn request(function: &str, input: &[u64]) -> Vec<u8> {
    let mut bytes = vec![0; NAME_BYTES];
    bytes[..function.len()].copy_from_slice(function.as_bytes());
    bytes.extend(input.iter().flat_map(|value| value.to_le_bytes()));
    bytes
}

fn control(device: &File, code: u32, input: &[u8], output: &mut [u8]) -> Result<usize> {
    let mut written = 0;
    // SAFETY: os ponteiros e tamanhos vêm das próprias fatias, que vivem durante a
    // chamada, e o arquivo foi aberto em modo síncrono.
    unsafe {
        DeviceIoControl(
            HANDLE(device.as_raw_handle()),
            code,
            Some(input.as_ptr().cast()),
            input.len() as u32,
            (!output.is_empty()).then_some(output.as_mut_ptr().cast()),
            output.len() as u32,
            Some(&mut written),
            None,
        )?;
    }
    Ok(written as usize)
}

/// Trava combinada entre programas de monitoramento (HWMonitor, HWiNFO, LibreHardwareMonitor...),
/// para que dois não usem o mesmo caminho ao mesmo tempo e troquem as leituras.
pub struct SharedLock(OwnedHandle);

impl SharedLock {
    /// O barramento PCI, por onde a AMD informa a temperatura.
    pub fn pci() -> Result<Self> {
        Self::new(w!(r"Global\Access_PCI"))
    }

    /// O chip de sensores da placa-mãe. O nome é o que o módulo LpcIO manda usar.
    pub fn board() -> Result<Self> {
        Self::new(w!(r"Global\Access_ISABUS.HTP.Method"))
    }

    fn new(name: PCWSTR) -> Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `descriptor` é alocado pelo Windows, usado só na criação e liberado em
        // seguida. O handle devolvido é novo e só nosso.
        unsafe {
            // Aberta a todos, como fazem os outros programas que usam esta trava.
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:(A;;GA;;;WD)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let mutex = CreateMutexW(Some(&attributes), false, name);
            LocalFree(Some(HLOCAL(descriptor.0)));
            Ok(Self(OwnedHandle::from_raw_handle(mutex?.0)))
        }
    }

    /// `None` se outro programa segurar a trava por muito tempo.
    pub fn with<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        let mutex = HANDLE(self.0.as_raw_handle());
        // SAFETY: o handle vive enquanto `self` existir.
        let wait = unsafe { WaitForSingleObject(mutex, 50) };
        if wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED {
            return None;
        }
        let result = action();
        // SAFETY: esta mesma thread acabou de obter a trava.
        let _ = unsafe { ReleaseMutex(mutex) };
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_codes_match_the_driver_header() {
        assert_eq!(IOCTL_LOAD_BINARY, 0xA1B2_2084);
        assert_eq!(IOCTL_EXECUTE, 0xA1B2_2104);
    }

    #[test]
    fn request_has_padded_name_then_parameters() {
        let bytes = request("ioctl_read_smn", &[0x0005_9800, 7]);
        assert_eq!(&bytes[..15], b"ioctl_read_smn\0");
        assert_eq!(bytes[32..40], [0x00, 0x98, 0x05, 0, 0, 0, 0, 0]);
        assert_eq!(bytes[40..], [7, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_busy_lock_is_not_waited_for_long() {
        let name = w!(r"Local\CoolheadTesteTrava");
        let ours = SharedLock::new(name).unwrap();
        let other = SharedLock::new(name).unwrap();
        let busy = ours.with(|| {
            std::thread::spawn(move || other.with(|| ()).is_none())
                .join()
                .unwrap()
        });
        assert_eq!(busy, Some(true));
        assert_eq!(ours.with(|| 1), Some(1));
    }
}
