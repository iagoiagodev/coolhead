//! Ajustes que o Coolhead faz no PC, sempre com registro do valor de antes e com Desfazer.
//!
//! A lista é fechada. Os do usuário são feitos pelo app. O ponto de restauração, o que
//! vale para o PC inteiro e a placa de vídeo pedem administrador e ficam no programa
//! `coolhead-ajustes`, que só entende os pedidos de [`Order`].

pub mod card;
pub mod cleanup;
mod folders;
pub mod guard;
mod journal;
pub mod off_limits;
mod order;
pub mod restore;
pub mod startup;
pub mod system;
pub mod user;
pub mod watch;

pub use journal::{Entry, Journal, Machine, Outcome, State, Status};
pub use order::{Answer, Order, Watch};

use serde::{Deserialize, Serialize};

/// Os ajustes da placa ainda não foram testados em uma placa de verdade. Sem a opção `placa` na
/// compilação, o app esconde e o programa de administrador recusa.
pub const CARD_READY: bool = cfg!(feature = "placa");
/// O mesmo para o clock a mais e a ventoinha, com a opção `placa-vigia`.
pub const WATCH_READY: bool = cfg!(feature = "placa-vigia");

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
    /// Entrega de atualizações para outros PCs.
    #[serde(rename = "entrega")]
    UpdateSharing,
    #[serde(rename = "diagnostico")]
    OptionalDiagnostics,
    #[serde(rename = "atividades")]
    ActivityHistory,
    #[serde(rename = "localizacao")]
    Location,
    #[serde(rename = "anuncios")]
    AdvertisingId,
    #[serde(rename = "placa-energia")]
    PowerLimit,
    #[serde(rename = "placa-clock")]
    ClockCeiling,
    /// MHz a mais no processador da placa.
    #[serde(rename = "placa-nucleo")]
    ClockOffset,
    #[serde(rename = "placa-ventoinha")]
    FanSpeed,
}

impl Tweak {
    pub const ALL: [Self; 18] = [
        Self::GameMode,
        Self::BackgroundRecording,
        Self::MouseAcceleration,
        Self::WindowedGames,
        Self::StartRecommendations,
        Self::HiddenExtensions,
        Self::TaskbarEndTask,
        Self::Animations,
        Self::PreferIpv4,
        Self::UpdateSharing,
        Self::OptionalDiagnostics,
        Self::ActivityHistory,
        Self::Location,
        Self::AdvertisingId,
        Self::PowerLimit,
        Self::ClockCeiling,
        Self::ClockOffset,
        Self::FanSpeed,
    ];

    /// Mexe na placa de vídeo: precisa de administrador e some quando o PC reinicia.
    pub fn is_card(self) -> bool {
        matches!(self, Self::PowerLimit | Self::ClockCeiling) || self.is_watched()
    }

    /// Só vale com o Coolhead aberto e o `coolhead-ajustes` tomando conta. Ver [`watch`].
    pub fn is_watched(self) -> bool {
        matches!(self, Self::ClockOffset | Self::FanSpeed)
    }

    /// Quem escreve é o `coolhead-ajustes`.
    pub fn needs_admin(self) -> bool {
        self.is_card() || self.is_system()
    }

    /// Vale para o PC inteiro.
    fn is_system(self) -> bool {
        SYSTEM.iter().any(|(tweak, _)| *tweak == self)
    }

    /// O valor já é o que o ajuste ligaria. Nos da placa não dá para saber: a pessoa escolhe.
    pub fn is_set(self, now: Value) -> bool {
        match now {
            // Sem a aceleração, os dois limites não fazem nada.
            Value::Mouse([_, _, acceleration]) => acceleration == 0,
            _ => self.target(now, None) == Some(now),
        }
    }

    /// O valor que o ajuste liga. Os da placa são escolhidos pela pessoa.
    fn target(self, before: Value, chosen: Option<u32>) -> Option<Value> {
        match self {
            Self::GameMode | Self::WindowedGames | Self::TaskbarEndTask => Some(Value::Number(1)),
            Self::BackgroundRecording
            | Self::StartRecommendations
            | Self::HiddenExtensions
            | Self::Animations => Some(Value::Number(0)),
            Self::MouseAcceleration => Some(Value::Mouse([0, 0, 0])),
            Self::PowerLimit | Self::ClockCeiling | Self::ClockOffset | Self::FanSpeed => {
                chosen.map(Value::Number)
            }
            _ => system::target(self, before),
        }
    }
}

/// Os que valem para o PC inteiro, com o nome que têm na ordem para o `coolhead-ajustes`.
const SYSTEM: [(Tweak, &str); 6] = [
    (Tweak::PreferIpv4, "ipv4"),
    (Tweak::UpdateSharing, "entrega"),
    (Tweak::OptionalDiagnostics, "diagnostico"),
    (Tweak::ActivityHistory, "atividades"),
    (Tweak::Location, "localizacao"),
    (Tweak::AdvertisingId, "anuncios"),
];

/// Um valor como o Windows ou a placa guarda. Energia em mW, clock em MHz e ventoinha em %.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Value {
    /// Não existia: desfazer é apagar.
    Missing,
    Number(u32),
    /// Os dois limites e a aceleração do ponteiro.
    Mouse([i32; 3]),
}
