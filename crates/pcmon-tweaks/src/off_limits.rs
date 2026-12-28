//! Programas em que o Coolhead nunca mexe: os do Windows e o antivírus.

use std::path::{Path, PathBuf};

use pcmon_core::key;
use serde::Deserialize;
use wmi::WMIConnection;

use crate::folders;

pub struct OffLimits(Vec<String>);

impl OffLimits {
    pub fn read() -> Self {
        let mut folders: Vec<_> = folders::windows().into_iter().collect();
        folders.extend(antivirus());
        Self(folders.iter().map(|folder| inside(folder)).collect())
    }

    pub fn has(&self, exe: &Path) -> bool {
        let exe = key(exe);
        // O Defender e as atualizações dele ficam fora da pasta do Windows.
        exe.contains(r"\windows defender")
            || exe.contains(r"\windowsapps\microsoftwindows.")
            || self.0.iter().any(|folder| exe.starts_with(folder))
    }
}

fn inside(folder: &Path) -> String {
    format!(r"{}\", key(folder).trim_end_matches('\\'))
}

/// As pastas dos antivírus que o Windows conhece. O Windows Server não tem esta lista.
///
/// <https://learn.microsoft.com/windows/win32/api/iwscapi/>
fn antivirus() -> Vec<PathBuf> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AntiVirusProduct {
        path_to_signed_product_exe: Option<String>,
    }
    let products: Vec<AntiVirusProduct> =
        WMIConnection::with_namespace_path(r"root\SecurityCenter2")
            .and_then(|wmi| wmi.query())
            .unwrap_or_default();
    products
        .into_iter()
        .filter_map(|product| product.path_to_signed_product_exe)
        .filter_map(|exe| folder_of(&folders::expand(&exe)))
        .collect()
}

/// Uma pasta que sobra curta demais, como `C:\Program Files`, pegaria outros programas.
fn folder_of(exe: &str) -> Option<PathBuf> {
    let folder = Path::new(exe.trim_matches('"')).parent()?;
    let deep = folder.is_absolute() && folder.components().count() > 3;
    deep.then(|| folder.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_and_its_antivirus_are_off_limits() {
        let list = OffLimits::read();
        for exe in [
            r"C:\Windows\explorer.exe",
            r"c:\windows\System32\SecurityHealthSystray.exe",
            r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe",
        ] {
            assert!(list.has(Path::new(exe)), "{exe}");
        }
        assert!(!list.has(Path::new(r"C:\Windows2\jogo.exe")));
        assert!(!list.has(Path::new(r"C:\Program Files\Programa\a.exe")));
    }

    #[test]
    fn a_wide_folder_is_not_taken() {
        assert_eq!(folder_of(r"C:\Program Files\a.exe"), None);
        assert_eq!(folder_of("windowsdefender://"), None);
        let folder = Some(r"C:\Program Files\Antivirus".into());
        assert_eq!(folder_of(r"C:\Program Files\Antivirus\a.exe"), folder);
    }
}
