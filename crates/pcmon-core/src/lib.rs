//! Leitura de sensores e informações do PC. O FPS precisa de administrador, e a temperatura da
//! CPU, de administrador ou do serviço do Coolhead. Sem isso, o resto continua funcionando.
//!
//! Regra do projeto: um sensor sem leitura é `None`, nunca zero.

mod ai_link;
mod app_window;
mod apps;
mod cpu_driver;
mod cpu_link;
mod fps;
mod gpu;
mod hotkeys;
mod info;
mod library;
mod model;
mod pdh;
mod sampler;
mod session;
mod store;

pub use ai_link::{AiAnswer, AiCall, AiClient, AiQuestion, AiTestPart, ai_pipe, ask_app, serve_ai};
pub use app_window::{AppWindow, Area};
pub use apps::{AppSample, AppsReader, RunningApp};
pub use cpu_link::serve_cpu_sensors;
pub use fps::slowest_fps;
pub use hotkeys::{
    BindingStates, Bindings, Hotkey, HotkeyAction, HotkeyState, Hotkeys, default_hotkeys,
    layout_key_names,
};
pub use info::read_system_info;
pub use library::{AppKind, Library, same_program};
pub use model::*;
pub use sampler::Sampler;
pub use session::{
    Change, Comparison, Game, PcSetup, Range, RecordingStatus, Session, SessionEnd, SessionReading,
    SessionStats, SessionSummary, Verdict, compare,
};
pub use store::{SessionStore, export_csv, load_settings, save_settings};
