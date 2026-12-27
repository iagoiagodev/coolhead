//! Painel desenhado dentro do jogo, para tela cheia exclusiva.
//!
//! EXPERIMENTAL. Carrega a `coolhead_ingame.dll` no jogo. Só com o pedido da pessoa para aquele jogo,
//! e nunca com anti-cheat por perto: nesse caso recusa, sem tentar contornar.

mod anti_cheat;
mod attach;
mod panel;

pub use attach::attach;
pub use panel::{PanelReader, PanelWriter};
