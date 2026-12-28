//! Telas Inicialização e Limpeza, e os atalhos para as Configurações do Windows.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use pcmon_core::{AppsReader, same_program};
use pcmon_tweaks::cleanup::{self, Cleaned, Group, Item};
use pcmon_tweaks::startup::{self, Change, Changes, Program};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::permission;

/// Quantos itens a tela mostra por nome em cada grupo. O tamanho conta todos.
const SHOWN: usize = 200;

/// Uma trava por tela: um pedido espera o outro.
pub struct Maintenance {
    changes: Mutex<Changes>,
    /// O que a pessoa viu na lista. Só isto pode ser apagado.
    found: Mutex<Vec<Item>>,
}

pub fn open(app: &AppHandle) -> tauri::Result<Arc<Maintenance>> {
    let path: PathBuf = app.path().app_data_dir()?.join("inicializacao.json");
    Ok(Arc::new(Maintenance {
        changes: Mutex::new(Changes::open(path)),
        found: Mutex::default(),
    }))
}

impl Maintenance {
    /// Ao fechar o app: espera uma limpeza ou troca em andamento.
    pub fn finish(&self) {
        drop(hold(&self.changes));
        drop(hold(&self.found));
    }
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|error| error.into_inner())
}

type Shared<'a> = State<'a, Arc<Maintenance>>;

async fn run<T: Send + 'static>(
    state: Shared<'_>,
    work: impl FnOnce(&Maintenance) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || work(&state))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    program: Program,
    /// Só com o programa aberto.
    memory_bytes: Option<u64>,
}

#[derive(Serialize)]
pub struct StartupInfo {
    programs: Vec<Listed>,
    /// Da mais nova para a mais antiga.
    changes: Vec<Change>,
}

#[tauri::command]
pub async fn startup_info(state: Shared<'_>) -> Result<StartupInfo, String> {
    run(state, |state| {
        let programs = startup::list()?;
        let changes = hold(&state.changes).list(&programs);
        // Sem a memória, a lista ainda serve.
        let open = AppsReader::new()
            .and_then(|mut reader| reader.sample(true))
            .unwrap_or_default();
        let memory = |path: &PathBuf| {
            open.iter()
                .filter(|app| app.path.as_ref().is_some_and(|p| same_program(p, path)))
                .filter_map(|app| app.memory_bytes)
                .reduce(|a, b| a + b)
        };
        let listed = programs.into_iter().map(|program| Listed {
            memory_bytes: program.path.as_ref().and_then(memory),
            program,
        });
        Ok(StartupInfo {
            programs: listed.collect(),
            changes,
        })
    })
    .await
}

/// A pessoa tocou na chave do programa.
#[tauri::command]
pub async fn set_startup(state: Shared<'_>, id: String, on: bool) -> Result<(), String> {
    run(state, move |state| hold(&state.changes).set(&id, on)).await
}

#[derive(Serialize)]
pub struct Found {
    group: Group,
    bytes: u64,
    total: usize,
    /// Os maiores primeiro.
    items: Vec<(String, u64)>,
}

/// Só lê.
#[tauri::command]
pub async fn cleanup_info(state: Shared<'_>) -> Result<Vec<Found>, String> {
    run(state, |state| {
        let mut found = hold(&state.found);
        *found = cleanup::scan()?;
        let group = |group| {
            let items: Vec<_> = found.iter().filter(|item| item.group == group).collect();
            Found {
                group,
                bytes: items.iter().map(|item| item.bytes).sum(),
                total: items.len(),
                items: items
                    .iter()
                    .take(SHOWN)
                    .map(|item| (item.path.to_string_lossy().into_owned(), item.bytes))
                    .collect(),
            }
        };
        Ok(Group::ALL.into_iter().map(group).collect())
    })
    .await
}

/// A pessoa já viu a lista e confirmou na tela.
#[tauri::command]
pub async fn clean_files(state: Shared<'_>, groups: Vec<Group>) -> Result<Cleaned, String> {
    run(state, move |state| {
        let mut found = hold(&state.found);
        let chosen: Vec<_> = found
            .extract_if(.., |item| groups.contains(&item.group))
            .collect();
        Ok(cleanup::clean(&chosen))
    })
    .await
}

/// O que só o Windows muda.
///
/// <https://learn.microsoft.com/windows/apps/develop/launch/launch-settings>
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Page {
    Startup,
    Delivery,
    Diagnostics,
    Activity,
    Location,
    Advertising,
    Taskbar,
    Graphics,
    Notifications,
}

#[tauri::command]
pub async fn open_windows_settings(page: Page) -> Result<(), String> {
    let address = match page {
        Page::Startup => "ms-settings:startupapps",
        Page::Delivery => "ms-settings:delivery-optimization",
        Page::Diagnostics => "ms-settings:privacy-feedback",
        Page::Activity => "ms-settings:privacy-activityhistory",
        Page::Location => "ms-settings:privacy-location",
        Page::Advertising => "ms-settings:privacy-general",
        Page::Taskbar => "ms-settings:taskbar",
        Page::Graphics => "ms-settings:display-advancedgraphics",
        Page::Notifications => "ms-settings:notifications",
    };
    tauri::async_runtime::spawn_blocking(move || permission::open_settings(address))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
