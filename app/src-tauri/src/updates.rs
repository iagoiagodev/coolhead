//! Atualizações pelos releases públicos do GitHub, sem token.

use tauri::AppHandle;
use velopack::sources::GithubSource;
use velopack::{Error, UpdateCheck, UpdateManager};

/// Quem mantém uma cópia do projeto, ou testa com um servidor local, troca ao compilar.
const REPOSITORY: &str = match option_env!("COOLHEAD_REPO") {
    Some(url) => url,
    None => "https://github.com/iagoiagodev/coolhead",
};

/// Falha quando o app não veio do instalador, como em desenvolvimento.
fn manager() -> Result<UpdateManager, Error> {
    UpdateManager::new(GithubSource::new(REPOSITORY, None, false), None, None)
}

/// Baixa a versão nova, se houver, e devolve o número dela.
fn download() -> Result<Option<String>, Error> {
    let manager = manager()?;
    match manager.check_for_updates()? {
        UpdateCheck::UpdateAvailable(update) => {
            manager.download_updates(&update, None)?;
            Ok(Some(update.TargetFullRelease.Version))
        }
        _ => Ok(None),
    }
}

/// Sem internet ou sem releases, não há o que a pessoa resolver: a próxima busca tenta de novo.
#[tauri::command]
pub async fn download_update() -> Option<String> {
    tauri::async_runtime::spawn_blocking(|| download().ok().flatten())
        .await
        .ok()
        .flatten()
}

/// Fecha o app, troca os arquivos e abre a versão nova.
#[tauri::command]
pub fn install_update(app: AppHandle) -> Result<(), String> {
    let manager = manager().map_err(|e| e.to_string())?;
    let update = manager
        .get_update_pending_restart()
        .ok_or("o arquivo baixado sumiu")?;
    manager
        .wait_exit_then_apply_updates(update, true, true, Vec::<String>::new())
        .map_err(|e| e.to_string())?;
    // Fecha pelo caminho normal, para o PresentMon encerrar direito.
    app.exit(0);
    Ok(())
}
