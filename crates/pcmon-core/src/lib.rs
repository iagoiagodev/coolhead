//! Leitura de sensores e informações do PC. Nada aqui precisa de administrador.
//!
//! Regra do projeto: um sensor sem leitura é `None`, nunca zero.

mod gpu;
mod info;
mod model;
mod pdh;
mod sampler;

pub use info::read_system_info;
pub use model::*;
pub use sampler::Sampler;
