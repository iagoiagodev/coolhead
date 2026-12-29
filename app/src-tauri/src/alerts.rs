//! Os avisos do Windows que a pessoa liga e desliga em Ajustes, Alertas.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use pcmon_core::{load_settings, save_settings};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Serialize, Deserialize)]
struct Saved {
    after_game: bool,
}

pub struct Alerts {
    file: PathBuf,
    after_game: AtomicBool,
}

impl Alerts {
    pub fn open(file: PathBuf) -> Self {
        let on = load_settings(&file).is_none_or(|saved: Saved| saved.after_game);
        Self {
            file,
            after_game: AtomicBool::new(on),
        }
    }

    /// O resumo de cada partida, quando o jogo fecha.
    pub fn after_game(&self) -> bool {
        self.after_game.load(Ordering::Relaxed)
    }
}

#[tauri::command]
pub fn game_alert(alerts: State<'_, Alerts>) -> bool {
    alerts.after_game()
}

#[tauri::command(async)]
pub fn set_game_alert(alerts: State<'_, Alerts>, on: bool) -> Result<(), String> {
    save_settings(&alerts.file, &Saved { after_game: on }).map_err(|error| error.to_string())?;
    alerts.after_game.store(on, Ordering::Relaxed);
    Ok(())
}
