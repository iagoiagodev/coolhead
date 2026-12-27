//! Diz se um programa é um jogo, usando só o que está no disco e no registro.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};

use serde::Serialize;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::core::{HSTRING, w};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppKind {
    Game,
    /// Há sinais de jogo, mas a pessoa precisa confirmar.
    MaybeGame,
    App,
}

#[derive(Default)]
pub struct Library {
    /// Programas que o próprio Windows reconheceu como jogo.
    windows_games: HashSet<String>,
    /// Pasta do jogo na Steam -> nome na loja.
    steam_games: HashMap<String, String>,
    /// Escolhas da pessoa: "é um jogo" ou "não é um jogo".
    chosen: HashMap<String, bool>,
    names: HashMap<String, String>,
}

impl Library {
    pub fn read() -> Self {
        Self {
            windows_games: windows_games(),
            steam_games: steam_games(),
            ..Default::default()
        }
    }

    pub fn choose(&mut self, exe: &Path, is_game: bool) {
        self.chosen.insert(key(exe), is_game);
    }

    pub fn kind(&self, exe: &Path) -> AppKind {
        let path = key(exe);
        if let Some(is_game) = self.chosen.get(&path) {
            return if *is_game {
                AppKind::Game
            } else {
                AppKind::App
            };
        }
        // O Java abre o Minecraft, mas também muitos programas comuns.
        let is_java = matches!(file_name(&path), "java.exe" | "javaw.exe");
        if self.windows_games.contains(&path) && !is_java {
            AppKind::Game
        } else if is_java && self.windows_games.contains(&path)
            // A Steam também vende programas que não são jogos.
            || self.steam_name(&path).is_some()
            || looks_like_game(exe, &path)
        {
            AppKind::MaybeGame
        } else {
            AppKind::App
        }
    }

    /// Nome para mostrar: o da Steam, ou o que o autor gravou no arquivo.
    pub fn name(&mut self, exe: &Path) -> String {
        let path = key(exe);
        if let Some(name) = self.names.get(&path) {
            return name.clone();
        }
        let name = self
            .steam_name(&path)
            .map(str::to_owned)
            .or_else(|| file_description(exe))
            .unwrap_or_else(|| {
                exe.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        self.names.insert(path, name.clone());
        name
    }

    fn steam_name(&self, path: &str) -> Option<&str> {
        let marker = r"\steamapps\common\";
        let start = path.find(marker)? + marker.len();
        let end = start + path[start..].find('\\')?;
        self.steam_games.get(&path[..end]).map(String::as_str)
    }
}

/// O Windows não diferencia maiúsculas em caminhos.
pub fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', r"\").to_lowercase()
}

pub fn same_program(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// Arquivos típicos dos motores Unity e Unreal.
fn looks_like_game(exe: &Path, path: &str) -> bool {
    path.ends_with("-win64-shipping.exe")
        || exe
            .parent()
            .is_some_and(|folder| folder.join("UnityPlayer.dll").is_file())
}

fn windows_games() -> HashSet<String> {
    let Ok(games) = CURRENT_USER.open(r"System\GameConfigStore\Children") else {
        return HashSet::new();
    };
    let Ok(ids) = games.keys() else {
        return HashSet::new();
    };
    ids.filter_map(|id| games.open(id).ok()?.get_string("MatchedExeFullPath").ok())
        .map(|path| key(Path::new(&path)))
        .collect()
}

fn steam_games() -> HashMap<String, String> {
    let root = CURRENT_USER
        .open(r"Software\Valve\Steam")
        .and_then(|steam| steam.get_string("SteamPath"))
        .or_else(|_| {
            LOCAL_MACHINE
                .open(r"SOFTWARE\WOW6432Node\Valve\Steam")
                .and_then(|steam| steam.get_string("InstallPath"))
        });
    let Ok(root) = root else {
        return HashMap::new();
    };
    let list = std::fs::read_to_string(Path::new(&root).join(r"steamapps\libraryfolders.vdf"))
        .unwrap_or_default();
    let mut libraries: Vec<PathBuf> = values(&list, "path").map(PathBuf::from).collect();
    libraries.push(root.into());

    let mut games = HashMap::new();
    for library in libraries {
        let apps = library.join("steamapps");
        for entry in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            if entry.path().extension().is_none_or(|ext| ext != "acf") {
                continue;
            }
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            let first = |name| values(&text, name).next();
            if let (Some(name), Some(folder)) = (first("name"), first("installdir")) {
                games.insert(key(&apps.join("common").join(folder)), name);
            }
        }
    }
    games
}

/// Valores de uma chave nos arquivos da Steam: linhas `"chave"  "valor"`.
fn values<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |line| {
        let rest = line.trim().strip_prefix('"')?.strip_prefix(name)?;
        let value = rest.strip_prefix('"')?.trim();
        let value = value.strip_prefix('"')?.strip_suffix('"')?;
        Some(value.replace(r#"\""#, "\"").replace(r"\\", r"\"))
    })
}

fn file_description(exe: &Path) -> Option<String> {
    let file = HSTRING::from(exe);
    // SAFETY: `data` tem o tamanho pedido pelo Windows; os ponteiros devolvidos apontam para
    // dentro dele, e os tamanhos são conferidos antes da leitura.
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        // u16 garante o alinhamento dos textos.
        let mut data = vec![0u16; (size as usize).div_ceil(2)];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut value, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
        let found = VerQueryValueW(
            data.as_ptr().cast(),
            w!(r"\VarFileInfo\Translation"),
            &mut value,
            &mut length,
        );
        if !found.as_bool() || length < 4 {
            return None;
        }
        let [language, codepage] = value.cast::<[u16; 2]>().read();
        let path = format!(r"\StringFileInfo\{language:04x}{codepage:04x}\FileDescription");
        let found = VerQueryValueW(
            data.as_ptr().cast(),
            &HSTRING::from(path),
            &mut value,
            &mut length,
        );
        if !found.as_bool() || length == 0 {
            return None;
        }
        let text = std::slice::from_raw_parts(value.cast::<u16>(), length as usize);
        let text = String::from_utf16_lossy(text);
        let text = text.trim_matches(['\0', ' ']);
        (!text.is_empty()).then(|| text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        Library {
            windows_games: [r"d:\jogos\a\a.exe", r"c:\java\javaw.exe"]
                .map(String::from)
                .into(),
            steam_games: HashMap::from([(
                r"c:\steam\steamapps\common\ittakestwo".into(),
                "It Takes Two".into(),
            )]),
            ..Default::default()
        }
    }

    #[test]
    fn kind_comes_from_known_lists_and_doubt_is_kept() {
        let library = library();
        let kind = |path: &str| library.kind(Path::new(path));
        assert_eq!(kind(r"D:\Jogos\A\A.exe"), AppKind::Game);
        assert_eq!(kind(r"C:\java\javaw.exe"), AppKind::MaybeGame);
        assert_eq!(
            kind(r"C:\Steam\steamapps\common\ItTakesTwo\bin\x.exe"),
            AppKind::MaybeGame
        );
        assert_eq!(kind(r"E:\y\Y-Win64-Shipping.exe"), AppKind::MaybeGame);
        assert_eq!(kind(r"C:\Windows\notepad.exe"), AppKind::App);
    }

    #[test]
    fn the_person_has_the_last_word() {
        let mut library = library();
        library.choose(Path::new(r"D:\jogos\a\A.exe"), false);
        library.choose(Path::new(r"C:\Windows\notepad.exe"), true);
        assert_eq!(library.kind(Path::new(r"D:\Jogos\A\A.exe")), AppKind::App);
        assert_eq!(
            library.kind(Path::new(r"C:\Windows\notepad.exe")),
            AppKind::Game
        );
    }

    #[test]
    fn steam_files_are_read() {
        let text =
            "\"AppState\"\n{\n\t\"name\"\t\t\"It Takes Two\"\n\t\"path\"\t\t\"D:\\\\Steam\"\n}";
        assert_eq!(values(text, "name").next().unwrap(), "It Takes Two");
        assert_eq!(values(text, "path").next().unwrap(), r"D:\Steam");
        assert_eq!(
            library().name(Path::new(r"C:\Steam\steamapps\common\ItTakesTwo\a.exe")),
            "It Takes Two"
        );
    }

    #[test]
    fn description_comes_from_the_real_file() {
        assert!(file_description(Path::new(r"C:\Windows\explorer.exe")).is_some());
        assert_eq!(file_description(Path::new(r"C:\nao-existe.exe")), None);
    }
}
