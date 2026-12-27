//! Texto do painel, em memória dividida entre o Coolhead e o jogo. O jogo só lê.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering, fence};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HLOCAL, INVALID_HANDLE_VALUE,
    LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS,
    MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::core::{HSTRING, w};

const VERSION: u32 = 1;
const TEXT_BYTES: usize = 1024;
/// Sem notícia do Coolhead por este tempo, o painel sai do jogo sozinho.
const SILENCE_MS: u64 = 5_000;

/// Todos os campos aceitam zero, que é como o Windows entrega a memória.
#[repr(C)]
struct Shared {
    version: AtomicU32,
    /// Ímpar enquanto o texto está sendo trocado.
    sequence: AtomicU32,
    closed: AtomicU32,
    length: AtomicU32,
    updated_ms: AtomicU64,
    text: [AtomicU8; TEXT_BYTES],
}

struct Mapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

// SAFETY: o endereço vale para o processo inteiro e o conteúdo só tem campos atômicos.
unsafe impl Send for Mapping {}
// SAFETY: idem.
unsafe impl Sync for Mapping {}

impl Mapping {
    fn view(handle: HANDLE, access: FILE_MAP) -> Result<Self> {
        // SAFETY: `handle` acabou de ser aberto e cobre pelo menos `Shared`.
        let view = unsafe { MapViewOfFile(handle, access, 0, 0, size_of::<Shared>()) };
        if view.Value.is_null() {
            let error = windows::core::Error::from_thread();
            // SAFETY: o handle é nosso e ninguém mais o usa.
            let _ = unsafe { CloseHandle(handle) };
            return Err(error).context("abrir a memória do painel");
        }
        Ok(Self { handle, view })
    }

    fn shared(&self) -> &Shared {
        // SAFETY: a memória vive até o `drop`, é alinhada em 64 KB e começa zerada.
        unsafe { &*self.view.Value.cast::<Shared>() }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: os dois foram abertos em `view` e não são usados depois daqui.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

fn name(pid: u32) -> HSTRING {
    HSTRING::from(format!(r"Local\CoolheadPainel-{pid}"))
}

/// Lado do Coolhead. Ao sair de uso, o painel some do jogo.
pub struct PanelWriter(Mapping);

impl PanelWriter {
    pub(crate) fn create(pid: u32) -> Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // O Coolhead pode estar como administrador e o jogo não: o jogo ganha só leitura.
        // SAFETY: `descriptor` vive durante a chamada e é liberado logo abaixo.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:(A;;GA;;;OW)(A;;GA;;;BA)(A;;GR;;;IU)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
        }
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: `security` e o nome vivem durante a chamada. O erro é lido antes de outra chamada.
        let (handle, existed) = unsafe {
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                Some(&raw const security),
                PAGE_READWRITE,
                0,
                size_of::<Shared>() as u32,
                &name(pid),
            );
            let existed = GetLastError() == ERROR_ALREADY_EXISTS;
            LocalFree(Some(HLOCAL(descriptor.0.cast::<c_void>())));
            (handle?, existed)
        };
        let mapping = Mapping::view(handle, FILE_MAP_READ | FILE_MAP_WRITE)?;
        if existed {
            bail!("o painel ainda está neste jogo; espere uns segundos e tente de novo");
        }
        let writer = Self(mapping);
        writer.set_text("");
        writer.0.shared().version.store(VERSION, Ordering::Release);
        Ok(writer)
    }

    /// Chame pelo menos uma vez por segundo, mesmo sem mudança: é o sinal de que o app está vivo.
    pub fn set_text(&self, text: &str) {
        let mut end = text.len().min(TEXT_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let shared = self.0.shared();
        shared.sequence.fetch_add(1, Ordering::AcqRel);
        fence(Ordering::Release);
        for (to, from) in shared.text.iter().zip(&text.as_bytes()[..end]) {
            to.store(*from, Ordering::Relaxed);
        }
        shared.length.store(end as u32, Ordering::Relaxed);
        shared.sequence.fetch_add(1, Ordering::Release);
        shared.updated_ms.store(now_ms(), Ordering::Release);
    }
}

impl Drop for PanelWriter {
    fn drop(&mut self) {
        self.0.shared().closed.store(1, Ordering::Release);
    }
}

/// Lado do jogo.
pub struct PanelReader(Mapping);

impl PanelReader {
    /// Painel feito para este mesmo processo.
    pub fn open() -> Result<Self> {
        // SAFETY: o nome vive durante a chamada.
        let handle =
            unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, &name(std::process::id())) }?;
        let mapping = Mapping::view(handle, FILE_MAP_READ)?;
        if mapping.shared().version.load(Ordering::Acquire) != VERSION {
            bail!("painel de outra versão do Coolhead");
        }
        Ok(Self(mapping))
    }

    pub fn is_closed(&self) -> bool {
        let shared = self.0.shared();
        let updated = shared.updated_ms.load(Ordering::Acquire);
        shared.closed.load(Ordering::Acquire) != 0 || now_ms().saturating_sub(updated) > SILENCE_MS
    }

    /// `false` se o texto estava sendo trocado: fica o anterior até o próximo quadro.
    pub fn read(&self, into: &mut String) -> bool {
        let shared = self.0.shared();
        let before = shared.sequence.load(Ordering::Acquire);
        let mut bytes = [0; TEXT_BYTES];
        let length = (shared.length.load(Ordering::Relaxed) as usize).min(TEXT_BYTES);
        for (to, from) in bytes[..length].iter_mut().zip(&shared.text) {
            *to = from.load(Ordering::Relaxed);
        }
        fence(Ordering::Acquire);
        if before % 2 != 0 || shared.sequence.load(Ordering::Relaxed) != before {
            return false;
        }
        let Ok(text) = std::str::from_utf8(&bytes[..length]) else {
            return false;
        };
        into.clear();
        into.push_str(text);
        true
    }
}

fn now_ms() -> u64 {
    // SAFETY: sem parâmetros e não falha.
    unsafe { GetTickCount64() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_crosses_and_closing_is_seen() {
        let writer = PanelWriter::create(std::process::id()).unwrap();
        assert!(PanelWriter::create(std::process::id()).is_err());
        let reader = PanelReader::open().unwrap();
        let mut text = String::new();

        writer.set_text("CPU 50 °C");
        assert!(reader.read(&mut text));
        assert_eq!(text, "CPU 50 °C");

        // O corte nunca parte uma letra acentuada ao meio.
        writer.set_text(&"é".repeat(TEXT_BYTES));
        assert!(reader.read(&mut text));
        assert_eq!(text, "é".repeat(TEXT_BYTES / 2));
        writer.set_text(&format!("a{}", "é".repeat(TEXT_BYTES)));
        assert!(reader.read(&mut text));
        assert_eq!(text.len(), TEXT_BYTES - 1);

        assert!(!reader.is_closed());
        drop(writer);
        assert!(reader.is_closed());
    }
}
