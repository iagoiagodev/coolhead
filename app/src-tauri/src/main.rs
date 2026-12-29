#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod admin;
mod ai;
mod alerts;
mod autostart;
mod background;
mod comparison;
mod exe_picker;
mod floating;
mod game_mode;
mod history;
mod icon;
mod maintenance;
mod numbers;
mod panel;
mod permission;
mod recording;
mod sessions;
mod single;
mod tests;
mod tray;
mod tweaks;
mod uninstall;
mod updates;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use admin::Start;
use ai::Ai;
use alerts::Alerts;
use game_mode::GameMode;
use history::History;
use maintenance::Maintenance;
use panel::Panel;
use pcmon_bench::Bench;
use pcmon_core::{PRESENTMON, Sampler, SystemInfo, read_system_info};
use permission::ServiceState;
use sessions::Watcher;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tray::Tray;
use tweaks::Tweaks;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};

/// Informações fixas do PC. Roda fora da thread da interface.
#[tauri::command]
async fn system_info() -> Result<SystemInfo, String> {
    tauri::async_runtime::spawn_blocking(read_system_info)
        .await
        .map_err(|e| e.to_string())
}

/// Onde fica guardada a placa que a pessoa escolheu como principal.
struct MainGpuFile(PathBuf);

/// `None` na escolha automática.
#[tauri::command]
fn main_gpu() -> Option<String> {
    pcmon_core::main_gpu()
}

#[tauri::command(async)]
fn set_main_gpu(file: tauri::State<'_, MainGpuFile>, id: Option<String>) -> Result<(), String> {
    pcmon_core::save_settings(&file.0, &id).map_err(|error| error.to_string())?;
    pcmon_core::set_main_gpu(id);
    Ok(())
}

/// Liga ou atualiza o serviço que lê o processador, os discos e o FPS. O Windows mostra o pedido de permissão ao usuário.
/// Devolve `false` se ele recusar.
#[tauri::command]
async fn turn_on_service() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(permission::turn_on_service)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn service_state() -> ServiceState {
    permission::service_state()
}

/// A janela principal. A thread dos sensores pergunta direto ao Windows: o Tauri responderia pela
/// thread da interface, que ao fechar espera por esta.
#[derive(Clone, Copy)]
struct MainWindow(isize);

impl MainWindow {
    fn is_open(self) -> bool {
        let window = HWND(self.0 as *mut _);
        // SAFETY: as funções aceitam qualquer número, mesmo o de uma janela que já fechou.
        unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() }
    }
}

/// Lê os sensores e leva a leitura a quem usa.
struct Sampling {
    app: AppHandle,
    presentmon: PathBuf,
    window: MainWindow,
    panel: Arc<Panel>,
    bench: Arc<Bench>,
    ai: Arc<Ai>,
    history: Arc<History>,
    watcher: Watcher,
    closing: Arc<AtomicBool>,
}

impl Sampling {
    /// Lê uma vez por segundo e avisa a interface, até o app fechar.
    fn run(mut self) {
        while !self.closing.load(Ordering::Relaxed) {
            // Se a leitura falhar, avisa e tenta abrir os sensores de novo.
            if let Err(error) = self.run_until_error() {
                // Sem sensores, ninguém vigia a temperatura do teste.
                self.bench.stop();
                self.panel.set_readings(None);
                self.ai.add_snapshot(None);
                self.watcher.interrupted();
                let _ = self.app.emit("sensor-error", error.to_string());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    fn run_until_error(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let Self {
            app,
            presentmon,
            window,
            panel,
            bench,
            ai,
            history,
            watcher,
            closing,
        } = self;
        let mut sampler = Sampler::new(Some(presentmon.as_path()))?;
        loop {
            // O teste anda na tela 2 vezes por segundo. Os sensores, 1.
            watcher.wait(Duration::from_millis(500), &mut sampler);
            if bench.is_running() {
                tests::send(app);
            }
            watcher.wait(Duration::from_millis(500), &mut sampler);
            if closing.load(Ordering::Relaxed) {
                watcher.close(&mut sampler);
                history.close();
                return Ok(());
            }
            // Sem ninguém para ver, o serviço nem mede.
            sampler
                .set_fps_needed(window.is_open() || panel.wants_frames() || watcher.wants_frames());
            let snapshot = sampler.sample()?;
            panel.set_readings(Some(&snapshot));
            bench.add_snapshot(&snapshot);
            ai.add_snapshot(Some(&snapshot));
            history.add(&snapshot);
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
}

fn main() {
    if std::env::args().len() == 1 && single::show_admin(single::APP) {
        return;
    }
    // Vem antes do resto: o instalador e o desinstalador abrem o app só para avisar e fechar.
    velopack::VelopackApp::build()
        .on_before_uninstall_fast_callback(|_| uninstall::clean())
        .run();
    if uninstall::asked_to_undo() {
        return uninstall::undo();
    }
    let quiet = autostart::asked();
    if !quiet && admin::ask(single::APP) == Start::Close {
        return;
    }
    let mut context = tauri::generate_context!();
    debug_assert_eq!(context.config().identifier, single::APP);
    let Some(single) = single::enter(single::APP, quiet) else {
        return;
    };
    if quiet {
        for window in &mut context.config_mut().app.windows {
            window.visible = false;
            // Escondida, ela ainda roubaria o teclado de quem já está digitando.
            window.focus = false;
        }
    }
    permission::prepare_service();
    let closing = Arc::new(AtomicBool::new(false));
    let threads = Arc::new(Mutex::new(Vec::new()));
    let (stop, running) = (Arc::clone(&closing), Arc::clone(&threads));
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            system_info,
            main_gpu,
            set_main_gpu,
            turn_on_service,
            service_state,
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
            panel::open_programs,
            panel::my_games,
            panel::game_options,
            panel::set_game_options,
            panel::set_is_game,
            panel::add_game,
            panel::set_hotkeys_only_in_game,
            sessions::sessions_info,
            sessions::start_recording,
            sessions::stop_recording,
            sessions::close_summary,
            recording::open_recording,
            recording::compare_recordings,
            recording::set_recording_note,
            recording::recording_csv,
            history::read_history,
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
            ai::apply_ai_plan,
            tweaks::tweaks_info,
            tweaks::apply_tweaks,
            tweaks::undo_tweaks,
            tweaks::stop_card_test,
            tweaks::open_restore,
            maintenance::startup_info,
            maintenance::set_startup,
            maintenance::cleanup_info,
            maintenance::clean_files,
            maintenance::open_windows_settings,
            game_mode::game_mode_info,
            game_mode::game_mode_programs,
            game_mode::set_game_mode,
            game_mode::set_game_mode_game,
            game_mode::set_game_mode_program,
            game_mode::undo_game_mode,
            background::background_info,
            comparison::comparison_info,
            comparison::start_comparison,
            comparison::cancel_comparison,
            autostart::autostart,
            autostart::set_autostart,
            alerts::game_alert,
            alerts::set_game_alert,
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
            WindowEvent::Resized(_) => {
                if let Some(window) = window.get_webview_window("main") {
                    tray::resized(&window);
                }
            }
            _ => {}
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            single.listen(handle.clone());
            let mut main_window = MainWindow(0);
            if let Some(window) = app.get_webview_window("main") {
                icon::fit(&window)?;
                main_window = MainWindow(window.hwnd()?.0 as isize);
            }
            let gpu_file = app.path().app_data_dir()?.join("placa.json");
            pcmon_core::set_main_gpu(pcmon_core::load_settings(&gpu_file).flatten());
            app.manage(MainGpuFile(gpu_file));
            let presentmon = app
                .path()
                .resolve(format!("presentmon/{PRESENTMON}"), BaseDirectory::Resource)?;
            let tweaks = tweaks::open(app.handle())?;
            app.manage(Arc::clone(&tweaks));
            app.manage(maintenance::open(app.handle())?);
            let orders = sessions::orders();
            let (panel, overlay) = Panel::start(
                handle.clone(),
                app.path().app_data_dir()?.join("overlay.json"),
                std::env::current_exe()?.with_file_name("coolhead_ingame.dll"),
                orders.0.clone(),
                Arc::clone(&stop),
            );
            app.manage(Arc::clone(&panel));
            let (tray, corner) = tray::start(
                handle.clone(),
                Arc::clone(&panel),
                app.path().app_data_dir()?,
            );
            if quiet && let Some(window) = app.get_webview_window("main") {
                tray.start_away(&window);
            }
            app.manage(tray);
            app.manage(Alerts::open(
                app.path().app_data_dir()?.join("alertas.json"),
            ));
            let bench = tests::open(app.handle())?;
            app.manage(Arc::clone(&bench));
            let data = app.path().app_data_dir()?;
            let (mode, playing) = game_mode::open(&data, Arc::clone(&panel));
            app.manage(Arc::clone(&mode));
            app.manage(background::open(Arc::clone(&mode)));
            let comparisons = comparison::open(&data, Arc::clone(&mode), Arc::clone(&tweaks));
            app.manage(Arc::clone(&comparisons));
            let tuning = (tweaks, Arc::clone(&comparisons));
            let ai = ai::open(app.handle(), Arc::clone(&bench), Box::new(tuning))?;
            app.manage(Arc::clone(&ai));
            let (list, watcher) = sessions::open(
                app.handle(),
                Arc::clone(&panel),
                (mode, comparisons),
                orders,
            )?;
            app.manage(list);
            let history = Arc::new(History::new(data.join("historico")));
            app.manage(Arc::clone(&history));
            let sampling = Sampling {
                app: handle,
                presentmon,
                window: main_window,
                panel,
                bench,
                ai,
                history,
                watcher,
                closing: Arc::clone(&stop),
            };
            let sampling = std::thread::spawn(move || sampling.run());
            running
                .lock()
                .unwrap()
                .extend([overlay, corner, playing, sampling]);
            Ok(())
        })
        .build(context)
        .expect("não foi possível abrir o app")
        .run(move |app, event| {
            // Espera as threads: o PresentMon encerra direito e o overlay sai do jogo.
            if let RunEvent::Exit = event {
                closing.store(true, Ordering::Relaxed);
                app.state::<Arc<Tray>>().close();
                app.state::<Arc<GameMode>>().close();
                app.state::<Arc<Panel>>().wake();
                app.state::<Arc<Bench>>().close();
                app.state::<Arc<Tweaks>>().finish();
                app.state::<Arc<Maintenance>>().finish();
                for thread in threads.lock().unwrap().drain(..) {
                    let _ = thread.join();
                }
            }
        });
}
