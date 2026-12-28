//! Limpeza de arquivos temporários. Não tem Desfazer.
//!
//! Só entram duas pastas do usuário, escritas aqui. Cada item da primeira camada é tudo ou nada:
//! se um arquivo dele é recente, está em uso ou é um atalho de pasta, o item inteiro fica.

use std::fs::{self, File, Metadata, OpenOptions};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED,
    FileDispositionInfo, GetFileInformationByHandle, GetFinalPathNameByHandleW,
    SetFileInformationByHandle,
};

use crate::folders;

const UNUSED: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Pasta mais funda que isto fica de fora.
const DEEPEST: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    /// A pasta de temporários do usuário.
    Temp,
    /// O que sobrou de programas que travaram.
    Reports,
}

impl Group {
    pub const ALL: [Self; 2] = [Self::Temp, Self::Reports];

    fn folders(self) -> Result<Vec<PathBuf>> {
        let local = folders::local_app_data()?;
        Ok(match self {
            Self::Temp => vec![local.join("Temp")],
            Self::Reports => vec![
                local.join("CrashDumps"),
                local.join(r"Microsoft\Windows\WER\ReportArchive"),
                local.join(r"Microsoft\Windows\WER\ReportQueue"),
            ],
        })
    }
}

/// Um arquivo solto ou uma pasta inteira que pode sair.
#[derive(Debug, Clone)]
pub struct Item {
    pub group: Group,
    pub path: PathBuf,
    pub bytes: u64,
    root: PathBuf,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Cleaned {
    pub bytes: u64,
    /// Itens que ficaram, inteiros ou em parte, porque mudaram ou entraram em uso.
    pub skipped: usize,
}

/// Só lê.
pub fn scan() -> Result<Vec<Item>> {
    let now = SystemTime::now();
    let mut items = Vec::new();
    for group in Group::ALL {
        for root in group.folders()? {
            items.extend(scan_folder(group, &root, now));
        }
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.bytes));
    Ok(items)
}

/// Apaga só o que está em `items` e que ainda atende às regras.
pub fn clean(items: &[Item]) -> Cleaned {
    clean_at(items, SystemTime::now())
}

fn scan_folder(group: Group, root: &Path, now: SystemTime) -> Vec<Item> {
    if !is_real_folder(root) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let content = content(&path, now)?;
            let bytes = content.iter().map(|(_, bytes)| bytes).sum();
            (bytes > 0).then(|| Item {
                group,
                path,
                bytes,
                root: root.to_owned(),
            })
        })
        .collect()
}

fn clean_at(items: &[Item], now: SystemTime) -> Cleaned {
    let mut cleaned = Cleaned::default();
    for item in items {
        let content = is_real_folder(&item.root)
            .then(|| content(&item.path, now))
            .flatten();
        let Some(content) = content else {
            cleaned.skipped += 1;
            continue;
        };
        let mut whole = true;
        // As pastas vêm depois do que está dentro delas.
        for (path, bytes) in content {
            match delete(&path, &item.root) {
                Ok(()) => cleaned.bytes += bytes,
                Err(_) => whole = false,
            }
        }
        cleaned.skipped += usize::from(!whole);
    }
    cleaned
}

/// Tudo o que há em um item, o de dentro antes. `None` se qualquer parte tiver que ficar.
fn content(path: &Path, now: SystemTime) -> Option<Vec<(PathBuf, u64)>> {
    let mut found = Vec::new();
    collect(path, now, 0, &mut found).then_some(found)
}

fn collect(path: &Path, now: SystemTime, depth: usize, found: &mut Vec<(PathBuf, u64)>) -> bool {
    // Não segue atalho: lê o próprio item.
    let Ok(data) = fs::symlink_metadata(path) else {
        return false;
    };
    if is_link(&data) || depth > DEEPEST {
        return false;
    }
    if data.is_dir() {
        let Ok(entries) = fs::read_dir(path) else {
            return false;
        };
        for entry in entries {
            let Ok(entry) = entry else { return false };
            if !collect(&entry.path(), now, depth + 1, found) {
                return false;
            }
        }
        // A data da pasta muda quando algo entra ou sai dela.
        if !is_unused(data.modified().ok(), now) || !is_unused(data.created().ok(), now) {
            return false;
        }
        found.push((path.to_owned(), 0));
        return true;
    }
    let times = [data.modified(), data.created(), data.accessed()];
    let unused = times.into_iter().all(|time| is_unused(time.ok(), now));
    if !unused || open_alone(path).is_err() {
        return false;
    }
    found.push((path.to_owned(), data.file_size()));
    true
}

fn is_unused(time: Option<SystemTime>, now: SystemTime) -> bool {
    time.and_then(|time| now.duration_since(time).ok())
        .is_some_and(|age| age > UNUSED)
}

fn is_link(data: &Metadata) -> bool {
    data.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

/// Falha se outro programa está com o arquivo aberto ou rodando. Somente leitura também falha.
fn open_alone(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .access_mode(GENERIC_READ.0 | GENERIC_WRITE.0 | DELETE.0)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?)
}

/// Confere e apaga pelo mesmo arquivo aberto, para nada trocar o caminho no meio.
fn delete(path: &Path, root: &Path) -> Result<()> {
    let file = if fs::symlink_metadata(path)?.is_dir() {
        OpenOptions::new()
            .access_mode(GENERIC_READ.0 | DELETE.0)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(path)?
    } else {
        open_alone(path)?
    };
    let handle = HANDLE(file.as_raw_handle());
    let mut data = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: o arquivo está aberto e `data` vive durante a chamada.
    unsafe { GetFileInformationByHandle(handle, &mut data)? };
    ensure!(
        data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
        "é um atalho"
    );
    let real = final_path(&file)?;
    let inside = real != root && real.starts_with(root);
    ensure!(inside, "fora da pasta permitida");
    let gone = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: a estrutura é a que esta classe pede. Pasta com algo dentro é recusada pelo Windows.
    unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfo,
            (&raw const gone).cast(),
            size_of_val(&gone) as u32,
        )?;
    }
    Ok(())
}

/// A pasta existe e o caminho dela não passa por nenhum atalho.
fn is_real_folder(root: &Path) -> bool {
    let folder = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(root);
    folder
        .map_err(Into::into)
        .and_then(|folder| final_path(&folder))
        .is_ok_and(|real| real == root)
}

fn final_path(file: &File) -> Result<PathBuf> {
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: o arquivo está aberto e o Windows recebe o tamanho do espaço.
    let length = unsafe {
        GetFinalPathNameByHandleW(
            HANDLE(file.as_raw_handle()),
            &mut buffer,
            FILE_NAME_NORMALIZED,
        )
    } as usize;
    ensure!(length > 0 && length < buffer.len(), "caminho sem leitura");
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]));
    let text = path.to_string_lossy();
    Ok(text
        .strip_prefix(r"\\?\")
        .map_or_else(|| path.clone(), PathBuf::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;
    use std::os::windows::fs::FileTimesExt;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("coolhead-limpeza-{}-{name}", std::process::id());
            let temp = std::env::temp_dir();
            let temp = final_path(&open_folder(&temp)).unwrap();
            let folder = temp.join(name);
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(folder.join("temp")).unwrap();
            Self(folder)
        }
        fn root(&self) -> PathBuf {
            self.0.join("temp")
        }
        fn file(&self, name: &str, days: u32) -> PathBuf {
            let path = self.root().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "12345").unwrap();
            age(&path, days);
            path
        }
        fn scan(&self) -> Vec<Item> {
            scan_folder(Group::Temp, &self.root(), SystemTime::now())
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn open_folder(path: &Path) -> File {
        OpenOptions::new()
            .access_mode(GENERIC_READ.0 | GENERIC_WRITE.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(path)
            .unwrap()
    }

    fn age(path: &Path, days: u32) {
        let time = SystemTime::now() - DAY * days;
        let times = FileTimes::new()
            .set_modified(time)
            .set_accessed(time)
            .set_created(time);
        open_folder(path).set_times(times).unwrap();
    }

    fn junction(link: &Path, target: &Path) {
        let status = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, target])
            .stdout(std::process::Stdio::null())
            .status();
        assert!(status.unwrap().success());
    }

    #[test]
    fn only_old_files_leave() {
        let folder = Folder::new("antigos");
        let old = folder.file("antigo.tmp", 8);
        let new = folder.file("novo.tmp", 6);
        folder.file(r"pasta\dentro\a.tmp", 30);
        age(&folder.root().join(r"pasta\dentro"), 30);
        age(&folder.root().join("pasta"), 30);
        // Um arquivo recente segura a pasta inteira.
        let mixed = folder.file(r"mista\velho.tmp", 30);
        folder.file(r"mista\novo.tmp", 1);
        age(&folder.root().join("mista"), 30);

        let items = folder.scan();
        assert_eq!(items.len(), 2);
        assert_eq!(items.iter().map(|item| item.bytes).sum::<u64>(), 10);
        let done = Cleaned {
            bytes: 10,
            skipped: 0,
        };
        assert_eq!(clean(&items), done);
        assert!(!old.exists() && !folder.root().join("pasta").exists());
        assert!(new.exists() && mixed.exists());
    }

    #[test]
    fn files_in_use_stay() {
        let folder = Folder::new("em-uso");
        let path = folder.file("aberto.tmp", 30);
        let items = folder.scan();
        assert_eq!(items.len(), 1);
        let open = File::open(&path).unwrap();
        assert!(folder.scan().is_empty());
        let kept = Cleaned {
            bytes: 0,
            skipped: 1,
        };
        assert_eq!(clean(&items), kept);
        drop(open);
        assert!(path.exists());
    }

    #[test]
    fn what_changed_after_the_list_stays() {
        let folder = Folder::new("mudou");
        let path = folder.file("a.tmp", 30);
        let items = folder.scan();
        fs::write(&path, "novo").unwrap();
        assert_eq!(clean(&items).skipped, 1);
        assert_eq!(fs::read_to_string(path).unwrap(), "novo");
    }

    #[test]
    fn links_to_other_folders_are_never_followed() {
        let folder = Folder::new("atalho");
        let outside = folder.0.join("documentos");
        fs::create_dir_all(&outside).unwrap();
        let mine = outside.join("a.tmp");
        fs::write(&mine, "meu").unwrap();
        age(&mine, 30);
        junction(&folder.root().join("atalho"), &outside);
        folder.file(r"pasta\a.tmp", 30);
        junction(&folder.root().join(r"pasta\atalho"), &outside);
        age(&folder.root().join("pasta"), 30);
        assert!(folder.scan().is_empty());

        // Uma pasta trocada por atalho depois da lista também não passa.
        folder.file(r"troca\a.tmp", 30);
        age(&folder.root().join("troca"), 30);
        let items = folder.scan();
        assert_eq!(items.len(), 1);
        fs::remove_dir_all(folder.root().join("troca")).unwrap();
        junction(&folder.root().join("troca"), &outside);
        assert_eq!(clean(&items).skipped, 1);
        assert!(delete(&folder.root().join(r"troca\a.tmp"), &folder.root()).is_err());

        // Nem quando a própria pasta permitida é um atalho.
        let link = folder.0.join("temp-atalho");
        junction(&link, &outside);
        assert!(scan_folder(Group::Temp, &link, SystemTime::now()).is_empty());
        assert!(mine.exists());
        for link in ["atalho", r"pasta\atalho", "troca"] {
            fs::remove_dir(folder.root().join(link)).unwrap();
        }
        fs::remove_dir(link).unwrap();
    }

    /// Só lê.
    #[test]
    fn reads_this_pc() {
        let items = scan().unwrap();
        let bytes: u64 = items.iter().map(|item| item.bytes).sum();
        println!("{} itens, {} MB", items.len(), bytes / 1_000_000);
    }
}
