//! Leitura de sensores e informações do PC. FPS e temperatura da CPU precisam de administrador;
//! sem ele, o resto continua funcionando.
//!
//! Regra do projeto: um sensor sem leitura é `None`, nunca zero.

mod cpu_driver;
mod fps;
mod gpu;
mod info;
mod model;
mod pdh;
mod sampler;

pub use info::read_system_info;
pub use model::*;
pub use sampler::Sampler;
