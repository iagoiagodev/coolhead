#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::time::Duration;

use pcmon_core::{Sampler, SystemInfo, read_system_info};
use tauri::{AppHandle, Emitter};

/// Informações fixas do PC. Roda fora da thread da interface.
#[tauri::command]
async fn system_info() -> Result<SystemInfo, String> {
    tauri::async_runtime::spawn_blocking(read_system_info)
        .await
        .map_err(|e| e.to_string())
}

/// Lê os sensores uma vez por segundo e avisa a interface.
fn sample_forever(app: &AppHandle) {
    loop {
        // Se a leitura falhar, avisa e tenta abrir os sensores de novo.
        if let Err(error) = sample_until_error(app) {
            let _ = app.emit("sensor-error", error.to_string());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn sample_until_error(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let mut sampler = Sampler::new()?;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        app.emit("snapshot", sampler.sample()?)?;
    }
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![system_info])
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || sample_forever(&handle));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("não foi possível abrir o app");
}
