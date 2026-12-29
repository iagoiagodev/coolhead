//! Abrir junto com o Windows, direto ao lado do relógio. Vem desligado.

use pcmon_tweaks::startup;

/// Quem abre é o Windows: sem janela na frente nem pedido de administrador.
const QUIET: &str = "--ao-lado-do-relogio";

pub fn asked() -> bool {
    std::env::args().nth(1).as_deref() == Some(QUIET)
}

fn command() -> std::io::Result<String> {
    Ok(format!(
        r#""{}" {QUIET}"#,
        std::env::current_exe()?.display()
    ))
}

#[tauri::command(async)]
pub fn autostart() -> Result<bool, String> {
    let command = command().map_err(|error| error.to_string())?;
    startup::opens_coolhead(&command).map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn set_autostart(on: bool) -> Result<(), String> {
    let command = command().map_err(|error| error.to_string())?;
    startup::open_coolhead(&command, on).map_err(|error| format!("{error:#}"))
}

/// Ao desinstalar. Uma entrada de outra cópia do Coolhead fica.
pub fn forget() {
    let _ = set_autostart(false);
}
