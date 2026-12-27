#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod permission;
mod updates;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pcmon_core::{Sampler, SystemInfo, read_system_info};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter, Manager, RunEvent};

/// Informações fixas do PC. Roda fora da thread da interface.
#[tauri::command]
async fn system_info() -> Result<SystemInfo, String> {
    tauri::async_runtime::spawn_blocking(read_system_info)
        .await
        .map_err(|e| e.to_string())
}

/// Liga o serviço que lê o processador. O Windows mostra o pedido de permissão ao usuário.
/// Devolve `false` se ele recusar.
#[tauri::command]
async fn turn_on_cpu_reading() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(permission::turn_on_service)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Lê os sensores uma vez por segundo e avisa a interface, até o app fechar.
fn sample_until_closed(app: &AppHandle, presentmon: &Path, closing: &AtomicBool) {
    while !closing.load(Ordering::Relaxed) {
        // Se a leitura falhar, avisa e tenta abrir os sensores de novo.
        if let Err(error) = sample_until_error(app, presentmon, closing) {
            let _ = app.emit("sensor-error", error.to_string());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn sample_until_error(
    app: &AppHandle,
    presentmon: &Path,
    closing: &AtomicBool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut sampler = Sampler::new(Some(presentmon))?;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if closing.load(Ordering::Relaxed) {
            return Ok(());
        }
        app.emit("snapshot", sampler.sample()?)?;
    }
}

fn main() {
    // Vem primeiro: o instalador e o desinstalador abrem o app só para avisar e fechar.
    velopack::VelopackApp::build()
        .on_before_uninstall_fast_callback(|_| permission::remove_service())
        .run();
    let closing = Arc::new(AtomicBool::new(false));
    let sampling = Arc::new(Mutex::new(None));
    let (stop, running) = (Arc::clone(&closing), Arc::clone(&sampling));
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            system_info,
            turn_on_cpu_reading,
            updates::download_update,
            updates::install_update
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let presentmon = app.path().resolve(
                "presentmon/PresentMon-2.6.1-x64.exe",
                BaseDirectory::Resource,
            )?;
            let thread =
                std::thread::spawn(move || sample_until_closed(&handle, &presentmon, &stop));
            *running.lock().unwrap() = Some(thread);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("não foi possível abrir o app")
        .run(move |_, event| {
            // Espera a leitura parar, para o PresentMon encerrar direito.
            if let RunEvent::Exit = event {
                closing.store(true, Ordering::Relaxed);
                if let Some(thread) = sampling.lock().unwrap().take() {
                    let _ = thread.join();
                }
            }
        });
}
