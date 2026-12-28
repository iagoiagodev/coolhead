//! Pastas do Windows perguntadas ao próprio Windows, e não às variáveis de ambiente.

use std::path::PathBuf;

use anyhow::Result;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonStartup, FOLDERID_LocalAppData, FOLDERID_Startup, FOLDERID_Windows,
    KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::{GUID, HSTRING};

pub(crate) fn local_app_data() -> Result<PathBuf> {
    known(&FOLDERID_LocalAppData)
}

pub(crate) fn windows() -> Result<PathBuf> {
    known(&FOLDERID_Windows)
}

pub(crate) fn startup() -> Result<PathBuf> {
    known(&FOLDERID_Startup)
}

pub(crate) fn common_startup() -> Result<PathBuf> {
    known(&FOLDERID_CommonStartup)
}

fn known(folder: &GUID) -> Result<PathBuf> {
    // SAFETY: o texto que o Windows devolve é copiado antes de ser liberado aqui.
    unsafe {
        let text = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None)?;
        let path = text.to_string();
        CoTaskMemFree(Some(text.as_ptr().cast()));
        Ok(path?.into())
    }
}

/// Troca `%NOME%` pelo valor.
pub(crate) fn expand(text: &str) -> String {
    let wide = HSTRING::from(text);
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: o Windows recebe o tamanho do espaço e devolve o tamanho com o zero do fim.
    let length = unsafe { ExpandEnvironmentStringsW(&wide, Some(&mut buffer)) } as usize;
    match length {
        1.. if length <= buffer.len() => String::from_utf16_lossy(&buffer[..length - 1]),
        _ => text.to_owned(),
    }
}
