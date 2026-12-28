//! Painel desenhado dentro do jogo, para tela cheia exclusiva.
//!
//! EXPERIMENTAL. Carrega a `coolhead_ingame.dll` no jogo. Só com o pedido da pessoa para aquele jogo,
//! e nunca com anti-cheat por perto: nesse caso recusa, sem tentar contornar.

mod anti_cheat;
mod attach;
mod panel;
mod stats;
mod view;

pub use anti_cheat::is_trace as is_anti_cheat;
pub use attach::{Protected, Unsupported, anti_cheat_in_game, anti_cheat_on_pc, attach};
pub use panel::{PanelReader, PanelWriter};
pub use stats::FrameStats;
pub use view::{
    MemoryReadings, Metric, Note, Notice, PanelConfig, PanelState, PanelStyle, PartReadings,
    PartView, Position, Readings, View, rgb, view,
};
