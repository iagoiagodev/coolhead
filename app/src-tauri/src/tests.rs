//! Testes de desempenho pedidos pela janela.

use std::sync::Arc;

use pcmon_bench::{Bench, BenchStore, Durations, Outcome, Part, View};
use pcmon_core::{PcSetup, read_system_info};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ai::Ai;

type Answer<T> = Result<T, String>;

pub fn open(app: &AppHandle) -> anyhow::Result<Arc<Bench>> {
    let store = BenchStore::open(app.path().app_data_dir()?.join("testes"))?;
    let disk_folder = app.path().app_local_data_dir()?;
    std::fs::create_dir_all(&disk_folder)?;
    let handle = app.clone();
    Ok(Bench::new(
        store,
        disk_folder,
        Durations::default(),
        move || send(&handle),
    ))
}

/// Manda o andamento para a janela.
pub fn send(app: &AppHandle) {
    if let Some(bench) = app.try_state::<Arc<Bench>>() {
        let view = bench.view();
        if let Some(ai) = app.try_state::<Arc<Ai>>() {
            ai.test_changed(&view);
        }
        let _ = app.emit("bench", view);
    }
}

#[derive(Serialize)]
pub struct BenchInfo {
    /// Duração prevista de cada teste.
    seconds: Vec<(Part, f64)>,
    results: Vec<Outcome>,
    view: View,
}

#[tauri::command(async)]
pub fn bench_info(bench: State<Arc<Bench>>) -> Answer<BenchInfo> {
    let parts = [Part::Cpu, Part::Gpu, Part::Memory, Part::Disk];
    Ok(BenchInfo {
        seconds: parts.map(|part| (part, bench.seconds(part))).into(),
        results: bench.store().list().map_err(|e| e.to_string())?,
        view: bench.view(),
    })
}

#[derive(Serialize)]
pub struct BenchPc {
    pc: PcSetup,
    disk: Option<String>,
}

/// As peças que serão testadas. Separado porque o Windows demora para responder.
#[tauri::command(async)]
pub fn bench_pc(bench: State<Arc<Bench>>) -> BenchPc {
    BenchPc {
        pc: PcSetup::from(&read_system_info()),
        disk: bench.disk_model(),
    }
}

#[tauri::command(async)]
pub fn start_tests(bench: State<Arc<Bench>>, parts: Vec<Part>) -> Answer<()> {
    bench.start(&parts).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn stop_tests(bench: State<Arc<Bench>>) {
    bench.stop();
}

#[tauri::command(async)]
pub fn set_test_note(bench: State<Arc<Bench>>, id: u64, part: Part, note: &str) -> Answer<()> {
    bench
        .store()
        .set_note(id, part, note)
        .map_err(|e| e.to_string())
}
