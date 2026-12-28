#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod floating;
mod icon;
mod panel;
mod permission;
mod sessions;
mod single;
mod tests;
mod tweaks;
mod updates;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai::Ai;
use panel::Panel;
use pcmon_bench::Bench;
use pcmon_core::{Sampler, SystemInfo, read_system_info};
use sessions::Watcher;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tweaks::Tweaks;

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
fn sample_until_closed(
    app: &AppHandle,
    presentmon: &Path,
    panel: &Panel,
    bench: &Bench,
    ai: &Ai,
    watcher: &mut Watcher,
    closing: &AtomicBool,
) {
    while !closing.load(Ordering::Relaxed) {
        // Se a leitura falhar, avisa e tenta abrir os sensores de novo.
        if let Err(error) = sample_until_error(app, presentmon, panel, bench, ai, watcher, closing)
        {
            // Sem sensores, ninguém vigia a temperatura do teste.
            bench.stop();
            panel.set_readings(None);
            ai.add_snapshot(None);
            watcher.interrupted();
            let _ = app.emit("sensor-error", error.to_string());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn sample_until_error(
    app: &AppHandle,
    presentmon: &Path,
    panel: &Panel,
    bench: &Bench,
    ai: &Ai,
    watcher: &mut Watcher,
    closing: &AtomicBool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut sampler = Sampler::new(Some(presentmon))?;
    loop {
        // O teste anda na tela 2 vezes por segundo. Os sensores, 1.
        watcher.wait(Duration::from_millis(500), &mut sampler);
        if bench.is_running() {
            tests::send(app);
        }
        watcher.wait(Duration::from_millis(500), &mut sampler);
        if closing.load(Ordering::Relaxed) {
            watcher.close(&mut sampler);
            return Ok(());
        }
        let snapshot = sampler.sample()?;
        panel.set_readings(Some(&snapshot));
        bench.add_snapshot(&snapshot);
        ai.add_snapshot(Some(&snapshot));
        if bench.is_running() {
            tests::send(app);
        }
        panel.add_frames(snapshot.fps_state, |pid, after| {
            sampler.frames_after(pid, after)
        });
        watcher.step(&snapshot, &mut sampler);
        app.emit("snapshot", snapshot)?;
    }
}

fn main() {
    // Vem primeiro: o instalador e o desinstalador abrem o app só para avisar e fechar.
    velopack::VelopackApp::build()
        .on_before_uninstall_fast_callback(|_| permission::remove_service())
        .run();
    let context = tauri::generate_context!();
    let Some(single) = single::enter(&context.config().identifier) else {
        return;
    };
    let closing = Arc::new(AtomicBool::new(false));
    let threads = Arc::new(Mutex::new(Vec::new()));
    let (stop, running) = (Arc::clone(&closing), Arc::clone(&threads));
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            system_info,
            turn_on_cpu_reading,
            panel::panel_info,
            panel::set_panel_on,
            panel::set_panel,
            panel::reset_panel_config,
            panel::set_panel_fahrenheit,
            panel::reset_panel_stats,
            panel::retry_panel,
            panel::set_panel_game,
            panel::panel_games,
            panel::open_windows,
            panel::pick_window,
            panel::floating,
            panel::set_floating_size,
            panel::capture_hotkeys,
            panel::set_hotkey,
            panel::reset_hotkeys,
            panel::key_names,
            sessions::sessions_info,
            sessions::start_recording,
            sessions::stop_recording,
            sessions::close_summary,
            tests::bench_info,
            tests::bench_pc,
            tests::start_tests,
            tests::stop_tests,
            tests::set_test_note,
            ai::ai_info,
            ai::set_ai_on,
            ai::connect_ai,
            ai::disconnect_ai,
            ai::answer_ai_request,
            tweaks::tweaks_info,
            tweaks::apply_tweaks,
            tweaks::undo_tweaks,
            tweaks::open_restore,
            updates::download_update,
            updates::install_update
        ])
        // A janela do overlay sozinha não pode manter o app aberto.
        .on_window_event(|window, event| match event {
            _ if window.label() != "main" => {}
            WindowEvent::Destroyed => window.app_handle().exit(0),
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(window) = window.get_webview_window("main") {
                    let _ = icon::fit(&window);
                }
            }
            _ => {}
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            single.listen(handle.clone());
            if let Some(window) = app.get_webview_window("main") {
                icon::fit(&window)?;
            }
            let presentmon = app.path().resolve(
                "presentmon/PresentMon-2.6.1-x64.exe",
                BaseDirectory::Resource,
            )?;
            app.manage(tweaks::open(app.handle())?);
            let orders = sessions::orders();
            let (panel, overlay) = Panel::start(
                handle.clone(),
                app.path().app_data_dir()?.join("overlay.json"),
                std::env::current_exe()?.with_file_name("coolhead_ingame.dll"),
                orders.0.clone(),
                Arc::clone(&stop),
            );
            app.manage(Arc::clone(&panel));
            let bench = tests::open(app.handle())?;
            app.manage(Arc::clone(&bench));
            let ai = ai::open(app.handle(), Arc::clone(&bench))?;
            app.manage(Arc::clone(&ai));
            let (list, mut watcher) = sessions::open(app.handle(), Arc::clone(&panel), orders)?;
            app.manage(list);
            let sampling = std::thread::spawn(move || {
                sample_until_closed(
                    &handle,
                    &presentmon,
                    &panel,
                    &bench,
                    &ai,
                    &mut watcher,
                    &stop,
                );
            });
            running.lock().unwrap().extend([overlay, sampling]);
            Ok(())
        })
        .build(context)
        .expect("não foi possível abrir o app")
        .run(move |app, event| {
            // Espera as threads: o PresentMon encerra direito e o overlay sai do jogo.
            if let RunEvent::Exit = event {
                closing.store(true, Ordering::Relaxed);
                app.state::<Arc<Panel>>().wake();
                app.state::<Arc<Bench>>().close();
                app.state::<Arc<Tweaks>>().finish();
                for thread in threads.lock().unwrap().drain(..) {
                    let _ = thread.join();
                }
            }
        });
}
