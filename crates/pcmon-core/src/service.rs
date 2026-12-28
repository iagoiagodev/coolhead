//! O serviço visto dos dois lados: o que ele atende e qual versão está instalada.

use std::fs::{File, OpenOptions};
use std::io::{Error, Read, Result};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest, Sha256};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW,
    SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_QUERY_CONFIG,
};
use windows::core::w;

use crate::fps_link::FrameServer;
use crate::{cpu_link, disk_link, fps_link, more_link};

/// Aumente só quando o serviço mudar de verdade: cada número novo é um pedido de administrador
/// para quem já usa. A 1 é a da 0.3.0, que não dizia a versão.
pub const SERVICE_VERSION: u32 = 3;
pub const PRESENTMON: &str = "PresentMon-2.6.1-x64.exe";
/// O PresentMon oficial, sem alteração, igual ao de `third_party/presentmon`.
pub const PRESENTMON_HASH: &str =
    "809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A";

/// Os canais abertos do serviço.
pub struct Serving(Arc<FrameServer>);

impl Serving {
    /// `folder` é a pasta do serviço, em que só um administrador escreve.
    pub fn start(folder: &Path) -> Result<Self> {
        cpu_link::serve()?;
        disk_link::serve()?;
        more_link::serve()?;
        Ok(Self(fps_link::serve(folder.join(PRESENTMON))?))
    }

    /// Encerra o PresentMon direito.
    pub fn close(&self) {
        self.0.close();
    }
}

/// Enquanto o arquivo fica aberto assim, ninguém troca nem apaga. Com `hash`, também confere.
pub fn hold(program: &Path, hash: Option<&str>) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(program)?;
    if let Some(hash) = hash
        && !has_hash(&file, hash)?
    {
        let name = program.file_name().unwrap_or_default().to_string_lossy();
        return Err(Error::other(format!(
            "o arquivo {name} não é o original. Instale o Coolhead de novo"
        )));
    }
    Ok(file)
}

/// O conteúdo é o esperado? `hash` é o SHA-256 em hexadecimal.
pub fn has_hash(mut content: impl Read, hash: &str) -> Result<bool> {
    let mut bytes = Vec::new();
    content.read_to_end(&mut bytes)?;
    let digest = Sha256::digest(&bytes);
    let found: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(found.eq_ignore_ascii_case(hash))
}

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: o handle é só nosso e não é usado depois daqui.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

/// A versão do serviço instalado neste PC. Não precisa de administrador.
pub fn installed_service() -> Option<u32> {
    // SAFETY: os handles são novos e só nossos. O Windows escreve no máximo o tamanho informado, e
    // o texto aponta para dentro do mesmo espaço, que vive até o fim.
    let command = unsafe {
        let manager = Handle(OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?);
        let service = OpenServiceW(manager.0, w!("CoolheadSensores"), SERVICE_QUERY_CONFIG);
        let service = Handle(service.ok()?);
        // O máximo que o Windows usa, com o alinhamento da estrutura.
        let mut config = [0u64; 1024];
        let bytes = size_of_val(&config) as u32;
        let start = config.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        QueryServiceConfigW(service.0, Some(start), bytes, &mut 0).ok()?;
        (*start).lpBinaryPathName.to_string().ok()?
    };
    Some(version_of(&command))
}

/// `"C:\...\coolhead-sensores.exe" servico 2`
fn version_of(command: &str) -> u32 {
    let (_, args) = command.rsplit_once('"').unwrap_or_default();
    let version = args.split_whitespace().nth(1);
    version.and_then(|text| text.parse().ok()).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comes_from_the_command() {
        let command = |args: &str| format!(r#""C:\Program Files\Coolhead\a.exe" {args}"#);
        assert_eq!(version_of(&command("servico")), 1);
        assert_eq!(version_of(&command("servico 2")), 2);
        assert_eq!(version_of(&command("servico x")), 1);
        assert_eq!(version_of(""), 1);
    }

    #[test]
    fn a_changed_file_is_noticed() {
        // Exemplo publicado do SHA-256.
        let hash = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert!(has_hash(&b"abc"[..], hash).unwrap());
        assert!(!has_hash(&b"abd"[..], hash).unwrap());
        assert!(!has_hash(&b"abc"[..], "").unwrap());
    }
}
