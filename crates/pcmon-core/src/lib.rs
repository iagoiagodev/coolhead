//! Leitura de sensores e informações do PC. FPS e temperatura da CPU precisam de administrador;
//! sem ele, o resto continua funcionando.
//!
//! Regra do projeto: um sensor sem leitura é `None`, nunca zero.

mod apps;
mod cpu_driver;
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

pub use apps::{AppSample, AppsReader};
pub use hotkeys::{
    BindingStates, Bindings, Hotkey, HotkeyAction, HotkeyState, Hotkeys, default_hotkeys,
};
pub use info::read_system_info;
pub use library::{AppKind, Library};
pub use model::*;
pub use sampler::Sampler;
pub use session::{
    Change, Comparison, Game, PcSetup, Range, RecordingStatus, Session, SessionEnd, SessionReading,
    SessionStats, SessionSummary, Verdict, compare,
};
pub use store::{SessionStore, export_csv};
