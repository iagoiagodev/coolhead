//! Programas abertos e quanto cada um usa do PC.

use std::collections::{BTreeMap, HashMap};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, STILL_ACTIVE};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow,
    GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

use crate::library::{AppKind, Library, key};
use crate::pdh::{Counter, Query};

#[derive(Debug, Clone, Serialize)]
pub struct AppSample {
    pub name: String,
    /// `None` quando o Windows não deixa ver o arquivo do programa.
    pub path: Option<PathBuf>,
    pub kind: AppKind,
    /// Processo dono da janela ou, sem janela, o primeiro do grupo.
    pub pid: u32,
    pub windows: u32,
    /// Todas as janelas estão minimizadas.
    pub minimized: bool,
    pub focused: bool,
    /// Parte do processador inteiro, somando os processos do programa.
    pub cpu_pct: Option<f64>,
    /// Memória só dele, como no Gerenciador de Tarefas.
    pub memory_bytes: Option<u64>,
    /// Parte da placa de vídeo mais ocupada por ele, como no Gerenciador de Tarefas.
    pub gpu_pct: Option<f64>,
}

pub struct AppsReader {
    query: Query,
    cpu: Option<Counter>,
    memory: Option<Counter>,
    gpu: Option<Counter>,
    pub library: Library,
}

impl AppsReader {
    /// Já faz a primeira coleta. Espere cerca de 1 s antes de [`AppsReader::sample`].
    pub fn new() -> Result<Self> {
        let query = Query::new()?;
        let reader = Self {
            // "Process V2" traz o número do processo no nome. Existe a partir do Windows 11.
            cpu: query.add(r"\Process V2(*)\% Processor Time"),
            memory: query.add(r"\Process V2(*)\Working Set - Private"),
            gpu: query.add(r"\GPU Engine(*)\Utilization Percentage"),
            query,
            library: Library::read(),
        };
        reader.query.collect()?;
        Ok(reader)
    }

    /// Programas com janela; com `hidden`, também os que rodam escondidos.
    pub fn sample(&mut self, hidden: bool) -> Result<Vec<AppSample>> {
        self.query.collect()?;
        let cpu = by_pid(self.query.values(self.cpu));
        let memory = by_pid(self.query.values(self.memory));
        let gpu = self.query.values(self.gpu);
        let engines: Vec<_> = gpu
            .iter()
            .filter_map(|(name, value)| Some((engine(name)?, *value)))
            .collect();
        let threads = std::thread::available_parallelism().map_or(1, usize::from) as f64;

        let mut windows: HashMap<u32, Vec<Window>> = HashMap::new();
        for window in open_windows() {
            windows.entry(window.pid).or_default().push(window);
        }

        let mut groups: BTreeMap<String, Group> = BTreeMap::new();
        let processes: Vec<_> = cpu
            .iter()
            .map(|(pid, (name, _))| (*pid, name.as_str()))
            .chain(
                // Sem o contador, a lista de janelas ainda funciona.
                windows
                    .keys()
                    .filter(|pid| !cpu.contains_key(pid))
                    .map(|pid| (*pid, "")),
            )
            .collect();
        for (pid, process) in processes {
            // 0 é o processador parado, não um programa.
            if pid == 0 {
                continue;
            }
            let path = open(pid).and_then(|process| exe_path(&process));
            let id = path.as_deref().map_or_else(|| process.to_owned(), key);
            if id.is_empty() {
                continue;
            }
            let group = groups.entry(id).or_insert_with(|| Group {
                process: process.to_owned(),
                path,
                pids: Vec::new(),
                windows: Vec::new(),
            });
            group.pids.push(pid);
            group
                .windows
                .extend(windows.remove(&pid).unwrap_or_default());
        }

        let mut apps: Vec<_> = groups
            .into_values()
            .filter(|group| hidden || !group.windows.is_empty())
            .map(|group| AppSample {
                name: match &group.path {
                    Some(path) => self.library.name(path),
                    None => group.process,
                },
                kind: group
                    .path
                    .as_deref()
                    .map_or(AppKind::App, |path| self.library.kind(path)),
                pid: group.windows.first().map_or(group.pids[0], |w| w.pid),
                windows: group.windows.len() as u32,
                minimized: !group.windows.is_empty() && group.windows.iter().all(|w| w.minimized),
                focused: group.windows.iter().any(|w| w.focused),
                cpu_pct: sum(&cpu, &group.pids).map(|v| (v / threads).clamp(0.0, 100.0)),
                memory_bytes: sum(&memory, &group.pids).map(|v| v as u64),
                gpu_pct: (!engines.is_empty()).then(|| busiest_engine(&engines, &group.pids)),
                path: group.path,
            })
            .collect();
        let order = |app: &AppSample| match app.kind {
            AppKind::Game => 0,
            AppKind::MaybeGame => 1,
            AppKind::App => 2,
        };
        apps.sort_by(|a, b| {
            order(a)
                .cmp(&order(b))
                .then((a.windows == 0).cmp(&(b.windows == 0)))
                .then(b.memory_bytes.cmp(&a.memory_bytes))
        });
        Ok(apps)
    }
}

struct Group {
    process: String,
    path: Option<PathBuf>,
    pids: Vec<u32>,
    windows: Vec<Window>,
}

/// Nomes no formato `programa:número`.
fn by_pid(values: BTreeMap<String, f64>) -> HashMap<u32, (String, f64)> {
    values
        .into_iter()
        .filter_map(|(name, value)| {
            let (process, pid) = name.rsplit_once(':')?;
            Some((pid.parse().ok()?, (process.to_owned(), value)))
        })
        .collect()
}

fn sum(values: &HashMap<u32, (String, f64)>, pids: &[u32]) -> Option<f64> {
    pids.iter()
        .filter_map(|pid| values.get(pid).map(|(_, value)| *value))
        .reduce(|a, b| a + b)
}

/// Separa `pid_123_luid_..._eng_0_engtype_3D` em processo e parte da placa.
fn engine(name: &str) -> Option<(u32, &str)> {
    let (pid, engine) = name.strip_prefix("pid_")?.split_once('_')?;
    Some((pid.parse().ok()?, engine))
}

fn busiest_engine(engines: &[((u32, &str), f64)], pids: &[u32]) -> f64 {
    let mut totals: HashMap<&str, f64> = HashMap::new();
    for ((pid, engine), value) in engines {
        if pids.contains(pid) {
            *totals.entry(engine).or_default() += value;
        }
    }
    totals.into_values().fold(0.0, f64::max).min(100.0)
}

struct Window {
    pid: u32,
    minimized: bool,
    focused: bool,
}

/// Janelas que aparecem na barra de tarefas.
fn open_windows() -> Vec<Window> {
    // SAFETY: consulta simples.
    let foreground = unsafe { GetForegroundWindow() };
    window_handles()
        .into_iter()
        .map(|window| Window {
            pid: owner(window),
            // SAFETY: consulta simples; janela que fechou no meio só devolve zero.
            minimized: unsafe { IsIconic(window).as_bool() },
            focused: window == foreground,
        })
        .collect()
}

/// Da frente para trás.
pub(crate) fn window_handles() -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` é o vetor passado logo abaixo, vivo durante toda a chamada.
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
        true.into()
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: a função só usa `handles` enquanto `EnumWindows` não volta.
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut handles as isize)) };
    handles.retain(|window| is_app_window(*window));
    handles
}

/// "Visível", mas fora da tela: em outra área de trabalho ou app da Microsoft Store suspenso.
pub(crate) fn is_cloaked(window: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` vive durante a chamada e o tamanho é o dele.
    let _ = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of_val(&cloaked) as u32,
        )
    };
    cloaked != 0
}

pub(crate) fn is_app_window(window: HWND) -> bool {
    // SAFETY: só consultas; janela que fechou no meio só devolve erro ou zero.
    unsafe {
        IsWindowVisible(window).as_bool()
            && !is_cloaked(window)
            && GetWindow(window, GW_OWNER).is_err()
            && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
            && GetWindowTextLengthW(window) > 0
    }
}

pub(crate) fn window_pid(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` vive durante a chamada.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

/// Janelas da Microsoft Store pertencem ao Windows; o app de verdade é dono de uma janela filha.
pub(crate) fn owner(window: HWND) -> u32 {
    struct Search {
        frame: u32,
        app: Option<u32>,
    }
    unsafe extern "system" fn check(child: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` é a variável logo abaixo, viva durante toda a chamada.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let pid = window_pid(child);
        search.app = (pid != search.frame && pid != 0).then_some(pid);
        search.app.is_none().into()
    }
    let frame = window_pid(window);
    let is_store_frame = open(frame)
        .and_then(|process| exe_path(&process))
        .is_some_and(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("ApplicationFrameHost.exe"))
        });
    if !is_store_frame {
        return frame;
    }
    let mut search = Search { frame, app: None };
    // SAFETY: `search` vive até `EnumChildWindows` voltar.
    let _ =
        unsafe { EnumChildWindows(Some(window), Some(check), LPARAM(&raw mut search as isize)) };
    search.app.unwrap_or(frame)
}

/// Um programa aberto.
pub struct RunningApp {
    pub pid: u32,
    pub path: PathBuf,
    /// Enquanto existir, o Windows não dá este número a outro processo.
    process: OwnedHandle,
}

impl RunningApp {
    /// Todos os que têm janela, com o da frente primeiro.
    pub fn with_window() -> Vec<Self> {
        let mut windows = open_windows();
        windows.sort_by_key(|window| !window.focused);
        let mut pids: Vec<u32> = Vec::new();
        for window in windows {
            if !pids.contains(&window.pid) {
                pids.push(window.pid);
            }
        }
        pids.into_iter().filter_map(Self::open).collect()
    }

    /// O que a pessoa está usando agora.
    pub fn foreground() -> Option<Self> {
        // SAFETY: consulta simples; sem janela na frente, vem nulo.
        let window = unsafe { GetForegroundWindow() };
        if window.is_invalid() {
            return None;
        }
        Self::open(owner(window))
    }

    pub(crate) fn open(pid: u32) -> Option<Self> {
        let process = open(pid)?;
        Some(Self {
            pid,
            path: exe_path(&process)?,
            process,
        })
    }

    pub fn has_exited(&self) -> bool {
        has_exited(&self.process)
    }
}

/// Acesso mínimo: só nome e se ainda está aberto. Não lê nada da memória do programa.
pub fn open(pid: u32) -> Option<OwnedHandle> {
    // SAFETY: o handle devolvido é novo e só nosso.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        Some(OwnedHandle::from_raw_handle(handle.0))
    }
}

pub fn has_exited(process: &OwnedHandle) -> bool {
    let mut code = 0;
    // SAFETY: o handle está aberto e `code` vive durante a chamada.
    unsafe { GetExitCodeProcess(HANDLE(process.as_raw_handle()), &mut code) }.is_ok()
        && code != STILL_ACTIVE.0 as u32
}

pub fn exe_path(process: &OwnedHandle) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: o handle está aberto e `length` é o tamanho do buffer.
    unsafe {
        QueryFullProcessImageNameW(
            HANDLE(process.as_raw_handle()),
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
        .ok()?;
    }
    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    Some(Path::new(&path).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_are_matched_to_processes() {
        let values = by_pid(BTreeMap::from([
            ("chrome:10".into(), 5.0),
            ("a:b:11".into(), 7.0),
            ("_Total".into(), 100.0),
        ]));
        assert_eq!(sum(&values, &[10, 11, 99]), Some(12.0));
        assert_eq!(sum(&values, &[99]), None);
    }

    /// Dois processos no mesmo motor somam; motores diferentes, não.
    #[test]
    fn gpu_use_is_the_busiest_engine() {
        let engines: Vec<_> = [
            ("pid_1_luid_a_eng_0_engtype_3D", 30.0),
            ("pid_2_luid_a_eng_0_engtype_3D", 20.0),
            ("pid_1_luid_a_eng_1_engtype_Copy", 40.0),
            ("pid_3_luid_a_eng_0_engtype_3D", 50.0),
        ]
        .into_iter()
        .map(|(name, value)| (engine(name).unwrap(), value))
        .collect();
        assert_eq!(busiest_engine(&engines, &[1, 2]), 50.0);
        assert_eq!(busiest_engine(&engines, &[9]), 0.0);
    }

    #[test]
    fn real_processes_are_listed() {
        let mut reader = AppsReader::new().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let apps = reader.sample(true).unwrap();
        let me = std::env::current_exe().unwrap();
        let test = apps
            .iter()
            .find(|app| {
                app.path
                    .as_deref()
                    .is_some_and(|path| key(path) == key(&me))
            })
            .unwrap();
        assert!(test.memory_bytes.unwrap() > 0);
        assert!(!has_exited(&open(std::process::id()).unwrap()));
    }
}
