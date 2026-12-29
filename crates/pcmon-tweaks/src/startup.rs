//! Programas que abrem junto com o Windows.
//!
//! Usa a mesma chave de ligar e desligar do Gerenciador de Tarefas: o programa continua instalado e
//! dá para religar pelo Windows também. Os de todas as contas pedem administrador: quem escreve é o
//! `coolhead-ajustes`.
//!
//! <https://learn.microsoft.com/windows/win32/setupapi/run-and-runonce-registry-keys>

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use pcmon_core::{Library, load_settings, save_settings};
use serde::{Deserialize, Serialize};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
    STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE, Type};

use crate::off_limits::OffLimits;
use crate::user::existing;
use crate::{Answer, Order, folders};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const ON: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const KEEP: usize = 200;
/// O nome do próprio Coolhead na lista da conta.
const COOLHEAD: &str = "Coolhead";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Program {
    /// De onde veio e o nome lá dentro, como `Run\Programa` ou `Todos\Run\Programa`.
    pub id: String,
    pub name: String,
    pub path: Option<PathBuf>,
    pub on: bool,
    /// Vale para todas as contas do PC.
    pub shared: bool,
}

/// Uma troca feita aqui, para a tela "O que mudou".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub id: String,
    pub name: String,
    /// Como ficou.
    pub on: bool,
    /// O que o Windows guardava antes. `None`: nada.
    before: Option<Vec<u8>>,
    /// Milissegundos desde 1970.
    pub at: u64,
    /// Quando deixou de valer.
    pub until: Option<u64>,
}

/// Lugares de onde o Windows abre programas: o ligado ou desligado fica em `approved`.
struct Place {
    /// O começo do `id` dos programas daqui.
    id: &'static str,
    root: &'static Key,
    /// `None`: a pasta Inicializar.
    run: Option<&'static str>,
    approved: &'static str,
}

const PLACES: [Place; 5] = [
    Place {
        id: "Run",
        root: CURRENT_USER,
        run: Some(RUN),
        approved: "Run",
    },
    Place {
        id: "StartupFolder",
        root: CURRENT_USER,
        run: None,
        approved: "StartupFolder",
    },
    Place {
        id: r"Todos\Run",
        root: LOCAL_MACHINE,
        run: Some(RUN),
        approved: "Run",
    },
    Place {
        id: r"Todos\Run32",
        root: LOCAL_MACHINE,
        run: Some(RUN_32),
        approved: "Run32",
    },
    Place {
        id: r"Todos\StartupFolder",
        root: LOCAL_MACHINE,
        run: None,
        approved: "StartupFolder",
    },
];

/// O lugar e o nome de um programa da lista.
fn find(id: &str) -> Option<(&'static Place, &str)> {
    const { &PLACES }.iter().find_map(|place| {
        let name = id.strip_prefix(place.id)?.strip_prefix('\\')?;
        Some((place, name))
    })
}

impl Place {
    /// Vale para todas as contas do PC.
    fn shared(&self) -> bool {
        self.id.starts_with("Todos")
    }

    /// O nome de cada um e o programa que ele abre.
    fn entries(&self) -> Result<Vec<(String, Option<PathBuf>)>> {
        let Some(run) = self.run else {
            let folder = if self.shared() {
                folders::common_startup()?
            } else {
                folders::startup()?
            };
            return Ok(shortcuts(&folder));
        };
        let Some(key) = existing(self.root.open(run))? else {
            return Ok(Vec::new());
        };
        Ok(key
            .values()?
            .filter(|(name, value)| {
                !name.is_empty() && matches!(value.ty(), Type::String | Type::ExpandString)
            })
            .filter_map(|(name, value)| {
                let command = String::try_from(value).ok()?;
                let path = program(&folders::expand(&command), Path::is_file);
                Some((name, path))
            })
            .collect())
    }

    fn switch(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let path = format!(r"{APPROVED}\{}", self.approved);
        let Some(key) = existing(self.root.open(path))? else {
            return Ok(None);
        };
        Ok(existing(key.get_value(name))?.map(|value| value.to_vec()))
    }

    fn set_switch(&self, name: &str, value: Option<&[u8]>) -> Result<()> {
        let key = self.root.create(format!(r"{APPROVED}\{}", self.approved))?;
        match value {
            Some(value) => key.set_bytes(name, Type::Bytes, value)?,
            None if existing(key.get_value(name))?.is_some() => key.remove_value(name)?,
            None => {}
        }
        Ok(())
    }
}

/// Os programas do Windows e o antivírus ficam de fora. Os da Loja só aparecem no Windows.
pub fn list() -> Result<Vec<Program>> {
    let off_limits = OffLimits::read();
    let mut library = Library::default();
    let mut programs = Vec::new();
    for place in &PLACES {
        for (name, path) in place.entries()? {
            if path.as_deref().is_some_and(|path| off_limits.has(path)) {
                continue;
            }
            let shown = match (&path, place.run) {
                (Some(path), Some(_)) => library.name(path),
                (_, Some(_)) => name.clone(),
                (_, None) => Path::new(&name)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            };
            programs.push(Program {
                id: format!(r"{}\{name}", place.id),
                name: shown,
                path,
                on: is_on(place.switch(&name)?.as_deref()),
                shared: place.shared(),
            });
        }
    }
    programs.sort_by_key(|program| (program.shared, program.name.to_lowercase()));
    Ok(programs)
}

/// O primeiro bit marca o desligado. Sem nada gravado, o Windows abre.
fn is_on(switch: Option<&[u8]>) -> bool {
    switch
        .and_then(|value| value.first())
        .is_none_or(|first| first & 1 == 0)
}

fn off(now: SystemTime) -> [u8; 12] {
    const FROM_1601_TO_1970: u128 = 116_444_736_000_000_000;
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let ticks = (since.as_nanos() / 100 + FROM_1601_TO_1970) as u64;
    let mut value = [0; 12];
    value[0] = 3;
    value[4..].copy_from_slice(&ticks.to_le_bytes());
    value
}

pub struct Changes {
    path: PathBuf,
    list: Vec<Change>,
}

impl Changes {
    pub fn open(path: PathBuf) -> Self {
        let list = load_settings(&path).unwrap_or_default();
        Self { path, list }
    }

    /// As trocas, da mais nova para a mais antiga. Fecha as que alguém mudou por fora.
    pub fn list(&mut self, programs: &[Program]) -> Vec<Change> {
        for change in self.list.iter_mut().filter(|c| c.until.is_none()) {
            let same = |program: &&Program| program.id == change.id;
            let now_on = programs.iter().find(same).map(|program| program.on);
            if now_on != Some(change.on) {
                change.until = Some(millis());
            }
        }
        self.list.iter().rev().cloned().collect()
    }

    /// Liga ou desliga um programa. `elevate` abre o `coolhead-ajustes` para os de todas as
    /// contas. Devolve `false` se a pessoa recusou o pedido do Windows.
    pub fn set(
        &mut self,
        id: &str,
        on: bool,
        elevate: impl FnOnce(&Order) -> Answer,
    ) -> Result<bool> {
        let program = list()?.into_iter().find(|program| program.id == id);
        let program = program.context("programa fora da lista")?;
        if program.on == on {
            return Ok(true);
        }
        let (place, name) = find(id).context("programa fora da lista")?;
        let before = place.switch(name)?;
        // Voltar atrás devolve o que o Windows guardava, sem inventar um valor novo.
        let open = self
            .list
            .iter()
            .rposition(|c| c.id == id && c.until.is_none() && c.on != on);
        let after = match open.map(|at| &self.list[at].before) {
            Some(old) if is_on(old.as_deref()) == on => old.clone(),
            _ if on => Some(ON.to_vec()),
            _ => Some(off(SystemTime::now()).to_vec()),
        };
        let old_list = self.list.clone();
        match open {
            Some(at) => self.list[at].until = Some(millis()),
            None => self.list.push(Change {
                id: id.into(),
                name: program.name,
                on,
                before,
                at: millis(),
                until: None,
            }),
        }
        let extra = self.list.len().saturating_sub(KEEP);
        self.list.drain(..extra);
        self.save()?;
        let answer = if place.shared() {
            elevate(&Order::Startup {
                id: id.into(),
                value: after,
            })
        } else {
            place.set_switch(name, after.as_deref())?;
            Answer::Done
        };
        if is_on(place.switch(name)?.as_deref()) == on {
            return Ok(true);
        }
        self.list = old_list;
        self.save()?;
        ensure!(answer == Answer::Refused, "o Windows não guardou a mudança");
        Ok(false)
    }

    fn save(&self) -> Result<()> {
        save_settings(&self.path, &self.list).context("gravar o registro da inicialização")
    }
}

/// O próprio Coolhead abre junto com o Windows? Desligado no Gerenciador de Tarefas também é não.
pub fn opens_coolhead(command: &str) -> Result<bool> {
    let place = const { &PLACES[0] };
    Ok(has_coolhead(command)? && is_on(place.switch(COOLHEAD)?.as_deref()))
}

/// Põe ou tira o próprio Coolhead da lista. Só tira a entrada que tem este mesmo comando.
pub fn open_coolhead(command: &str, on: bool) -> Result<()> {
    let place = const { &PLACES[0] };
    if on {
        CURRENT_USER.create(RUN)?.set_string(COOLHEAD, command)?;
        place.set_switch(COOLHEAD, None)?;
    } else if has_coolhead(command)? {
        CURRENT_USER.create(RUN)?.remove_value(COOLHEAD)?;
        place.set_switch(COOLHEAD, None)?;
    }
    ensure!(
        opens_coolhead(command)? == on,
        "o Windows não guardou a mudança"
    );
    Ok(())
}

fn has_coolhead(command: &str) -> Result<bool> {
    let Some(key) = existing(CURRENT_USER.open(RUN))? else {
        return Ok(false);
    };
    Ok(
        existing(key.get_string(COOLHEAD))?
            .is_some_and(|saved| saved.eq_ignore_ascii_case(command)),
    )
}

/// Só para o `coolhead-ajustes`. O programa tem de estar na lista, que já deixa de fora os do
/// Windows e o antivírus.
pub fn set_shared(id: &str, value: Option<&[u8]>) -> Result<()> {
    let listed = list()?
        .iter()
        .any(|program| program.shared && program.id == id);
    ensure!(listed, "programa fora da lista");
    let size = value.map_or(ON.len(), <[u8]>::len);
    ensure!(size == ON.len(), "valor fora da lista");
    let (place, name) = find(id).context("programa fora da lista")?;
    place.set_switch(name, value)
}

fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

/// O programa de uma linha de comando. Sem aspas, o Windows tenta cada espaço como fim do nome.
fn program(command: &str, is_file: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let command = command.trim();
    if let Some(quoted) = command.strip_prefix('"') {
        return Some(quoted.split('"').next()?.into());
    }
    let ends = command.match_indices(' ').map(|(at, _)| at);
    ends.chain([command.len()])
        .flat_map(|end| [command[..end].into(), format!("{}.exe", &command[..end])])
        .map(PathBuf::from)
        .find(|path| path.is_absolute() && is_file(path))
}

fn shortcuts(folder: &Path) -> Vec<(String, Option<PathBuf>)> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| !entry.file_name().eq_ignore_ascii_case("desktop.ini"))
        .map(|entry| {
            let path = entry.path();
            let is_shortcut = path
                .extension()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("lnk"));
            let target = if is_shortcut {
                target(&path).ok()
            } else {
                Some(path)
            };
            (entry.file_name().to_string_lossy().into_owned(), target)
        })
        .collect()
}

/// Lê o atalho sem procurar o alvo nem abrir janela.
fn target(shortcut: &Path) -> Result<PathBuf> {
    let mut buffer = [0u16; 1024];
    // SAFETY: os objetos vivem durante as chamadas e o Windows recebe o tamanho do espaço.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&HSTRING::from(shortcut), STGM_READ)?;
        link.GetPath(&mut buffer, std::ptr::null_mut(), 0)?;
    }
    let length = buffer.iter().position(|unit| *unit == 0).unwrap_or(0);
    ensure!(length > 0, "atalho sem programa");
    Ok(String::from_utf16_lossy(&buffer[..length]).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_program_in_a_command_line() {
        let disk = |path: &Path| path == Path::new(r"C:\Program Files\A B\app.exe");
        let expected = Some(PathBuf::from(r"C:\Program Files\A B\app.exe"));
        for command in [
            r#""C:\Program Files\A B\app.exe" --oculto"#,
            r"C:\Program Files\A B\app.exe --oculto",
            r"C:\Program Files\A B\app /x",
            r"C:\Program Files\A B\app.exe",
        ] {
            assert_eq!(program(command, disk), expected, "{command}");
        }
        assert_eq!(program("app.exe", disk), None);
        assert_eq!(program("", disk), None);
    }

    #[test]
    fn reads_the_windows_switch() {
        assert!(is_on(None) && is_on(Some(&ON)) && is_on(Some(&[6, 0])));
        let off = off(UNIX_EPOCH);
        assert!(!is_on(Some(&off)));
        assert_eq!(off[4..], 116_444_736_000_000_000u64.to_le_bytes());
    }

    #[test]
    fn a_change_made_elsewhere_closes_ours() {
        let change = |id: &str| Change {
            id: id.into(),
            name: "A".into(),
            on: false,
            before: None,
            at: 1,
            until: None,
        };
        let program = |id: &str, on| Program {
            id: id.into(),
            name: "A".into(),
            path: None,
            on,
            shared: false,
        };
        let mut changes = Changes {
            path: PathBuf::new(),
            list: vec![change(r"Run\a"), change(r"Run\b"), change(r"Run\c")],
        };
        let left = changes.list(&[program(r"Run\a", false), program(r"Run\b", true)]);
        let open: Vec<_> = left.iter().filter(|c| c.until.is_none()).collect();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].id, r"Run\a");
    }

    #[test]
    fn every_id_leads_to_its_own_place() {
        for place in &PLACES {
            let id = format!(r"{}\Um \ nome", place.id);
            let (found, name) = find(&id).unwrap();
            assert_eq!((found.id, name), (place.id, r"Um \ nome"));
        }
        assert!(find(r"Outro\a").is_none() && find("Run").is_none());
        // Este não está em lista nenhuma.
        assert!(set_shared(r"Todos\Run\coolhead-não-existe", None).is_err());
        assert!(set_shared(r"Run\coolhead-não-existe", None).is_err());
    }

    /// Só lê.
    #[test]
    fn reads_this_pc() {
        let programs = list().unwrap();
        let on = programs.iter().filter(|program| program.on).count();
        let missing = programs.iter().filter(|p| p.path.is_none()).count();
        println!(
            "{} programas, {on} ligados, {missing} sem caminho",
            programs.len()
        );
    }
}
