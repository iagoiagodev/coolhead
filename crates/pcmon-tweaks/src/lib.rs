//! Ajustes que o Coolhead faz no PC, sempre com registro do valor de antes e com Desfazer.
//!
//! A lista é fechada. Os do usuário são feitos pelo app. O ponto de restauração, a rede e a
//! placa de vídeo pedem administrador e ficam no programa `coolhead-ajustes`, que só entende os
//! pedidos de [`Order`].

pub mod card;
pub mod cleanup;
mod folders;
mod journal;
pub mod network;
pub mod off_limits;
mod order;
pub mod restore;
pub mod startup;
pub mod user;

pub use journal::{Entry, Journal, Machine, Outcome, State, Status};
pub use order::{Answer, Order};

use serde::{Deserialize, Serialize};

/// Os ajustes da placa ainda não foram testados em uma placa de verdade. Sem a opção `placa` na
/// compilação, o app esconde e o programa de administrador recusa.
pub const CARD_READY: bool = cfg!(feature = "placa");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tweak {
    #[serde(rename = "modo-jogo")]
    GameMode,
    #[serde(rename = "gravacao")]
    BackgroundRecording,
    #[serde(rename = "mouse")]
    MouseAcceleration,
    #[serde(rename = "janela")]
    WindowedGames,
    #[serde(rename = "recomendacoes")]
    StartRecommendations,
    #[serde(rename = "extensoes")]
    HiddenExtensions,
    #[serde(rename = "finalizar-tarefa")]
    TaskbarEndTask,
    #[serde(rename = "animacoes")]
    Animations,
    #[serde(rename = "ipv4")]
    PreferIpv4,
    #[serde(rename = "placa-energia")]
    PowerLimit,
    #[serde(rename = "placa-clock")]
    ClockCeiling,
}

impl Tweak {
    pub const ALL: [Self; 11] = [
        Self::GameMode,
        Self::BackgroundRecording,
        Self::MouseAcceleration,
        Self::WindowedGames,
        Self::StartRecommendations,
        Self::HiddenExtensions,
        Self::TaskbarEndTask,
        Self::Animations,
        Self::PreferIpv4,
        Self::PowerLimit,
        Self::ClockCeiling,
    ];

    /// Mexe na placa de vídeo: precisa de administrador e some quando o PC reinicia.
    pub fn is_card(self) -> bool {
        matches!(self, Self::PowerLimit | Self::ClockCeiling)
    }

    /// Quem escreve é o `coolhead-ajustes`.
    pub fn needs_admin(self) -> bool {
        self.is_card() || self == Self::PreferIpv4
    }

    /// O valor que o ajuste liga. Os da placa são escolhidos pela pessoa.
    fn target(self, before: Value, chosen: Option<u32>) -> Option<Value> {
        match self {
            Self::GameMode | Self::WindowedGames | Self::TaskbarEndTask => Some(Value::Number(1)),
            Self::BackgroundRecording
            | Self::StartRecommendations
            | Self::HiddenExtensions
            | Self::Animations => Some(Value::Number(0)),
            Self::PreferIpv4 => Some(network::preferring(before)),
            Self::MouseAcceleration => Some(Value::Mouse([0, 0, 0])),
            Self::PowerLimit | Self::ClockCeiling => chosen.map(Value::Number),
        }
    }
}

/// Um valor como o Windows ou a placa guarda. Energia em mW e clock em MHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Value {
    /// Não existia: desfazer é apagar.
    Missing,
    Number(u32),
    /// Os dois limites e a aceleração do ponteiro.
    Mouse([i32; 3]),
}
