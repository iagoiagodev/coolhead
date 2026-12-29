//! Leitura de sensores e informações do PC. O FPS, a temperatura da CPU e a placa-mãe precisam de
//! administrador ou do serviço do Coolhead. Sem isso, o resto continua funcionando.
//!
//! Regra do projeto: um sensor sem leitura é `None`, nunca zero.

mod ai_link;
mod app_window;
mod apps;
mod board;
mod control;
mod cpu_driver;
mod cpu_link;
mod disk_health;
mod disk_link;
mod fps;
mod fps_link;
mod gpu;
mod hotkeys;
mod info;
mod launch;
mod library;
mod link;
mod model;
mod more_link;
mod pawnio;
mod pdh;
mod sampler;
mod service;
mod session;
mod store;
mod super_io;

pub use ai_link::{
    AiAnswer, AiCall, AiClient, AiPlanItem, AiQuestion, AiTestPart, ai_pipe, ask_app, serve_ai,
};
pub use app_window::{AppWindow, Area};
pub use apps::{AppSample, AppsReader, RunningApp};
pub use control::{PowerPlan, ask_to_close, has_window, on_mains, reopen};
pub use cpu_driver::is_supported_cpu;
pub use fps::slowest_fps;
pub use gpu::{main_gpu, set_main_gpu};
pub use hotkeys::{
    BindingStates, Bindings, Hotkey, HotkeyAction, HotkeyState, Hotkeys, default_hotkeys,
    layout_key_names,
};
pub use info::read_system_info;
pub use launch::{Launched, open_as_user};
pub use library::{AppKind, Library, key, same_program};
pub use model::*;
pub use sampler::Sampler;
pub use service::{
    PRESENTMON, PRESENTMON_HASH, SERVICE_VERSION, Serving, has_hash, hold, installed_service,
};
pub use session::{
    Change, Comparison, Game, PcSetup, Range, RecordingStatus, Session, SessionEnd, SessionReading,
    SessionStats, SessionSummary, Verdict, compare,
};
pub use store::{SessionStore, export_csv, load_settings, save_settings, write_csv};
