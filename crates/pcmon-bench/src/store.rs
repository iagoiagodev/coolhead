//! Resultados salvos no PC, um arquivo JSON por peça e por teste.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use pcmon_core::{PcSetup, Range, load_settings, save_settings};
use serde::{Deserialize, Serialize};

use crate::{Part, Score};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    /// Começo do teste, em ms desde 1970. As peças de um "testar tudo" têm o mesmo.
    pub id: u64,
    /// Só vale comparar resultados da mesma versão.
    pub version: u32,
    #[serde(flatten)]
    pub score: Score,
    /// Modelo da placa de vídeo ou do disco testado.
    pub device: Option<String>,
    /// A medida principal durante o teste: ms por quadro, pontos, GB/s ou MB/s.
    pub chart: Vec<f32>,
    /// O quadro mais demorado de cada parte do teste, em ms. Vazio nas outras peças e nos
    /// resultados salvos antes de o app guardar isto.
    #[serde(default)]
    pub worst: Vec<f32>,
    pub temperature_c: Option<Range>,
    pub clock_mhz: Option<Range>,
    pub power_w: Option<Range>,
    pub pc: PcSetup,
    #[serde(default)]
    pub note: String,
}

pub struct BenchStore {
    folder: PathBuf,
}

impl BenchStore {
    pub fn open(folder: impl Into<PathBuf>) -> Result<Self> {
        let folder = folder.into();
        fs::create_dir_all(&folder).context("criar a pasta dos testes")?;
        Ok(Self { folder })
    }

    pub fn save(&self, outcome: &Outcome) -> Result<()> {
        save_settings(&self.path(outcome.id, outcome.score.part()), outcome)
    }

    /// Do mais novo para o mais antigo. Arquivo estragado fica de fora e não some do disco.
    pub fn list(&self) -> Result<Vec<Outcome>> {
        let mut outcomes: Vec<Outcome> = fs::read_dir(&self.folder)?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|path| load_settings(&path))
            .collect();
        outcomes.sort_by_key(|outcome| std::cmp::Reverse(outcome.id));
        Ok(outcomes)
    }

    pub fn set_note(&self, id: u64, part: Part, note: &str) -> Result<()> {
        let mut outcome: Outcome =
            load_settings(&self.path(id, part)).context("esse teste não existe mais")?;
        outcome.note = note.trim().chars().take(80).collect();
        self.save(&outcome)
    }

    fn path(&self, id: u64, part: Part) -> PathBuf {
        let part = match part {
            Part::Cpu => "processador",
            Part::Gpu => "placa",
            Part::Memory => "memoria",
            Part::Disk => "disco",
        };
        self.folder.join(format!("{id}-{part}.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes_survive_the_disk() {
        let folder = std::env::temp_dir().join(format!("coolhead-testes-{}", std::process::id()));
        let store = BenchStore::open(&folder).unwrap();
        let first = Outcome {
            id: 1,
            version: 1,
            score: Score::Memory {
                read_gb_s: 38.5,
                latency_ns: 78.0,
            },
            device: None,
            chart: vec![38.0, 39.0],
            worst: Vec::new(),
            temperature_c: None,
            clock_mhz: None,
            power_w: None,
            pc: PcSetup::default(),
            note: String::new(),
        };
        let second = Outcome {
            id: 2,
            ..first.clone()
        };
        store.save(&first).unwrap();
        store.save(&second).unwrap();
        fs::write(folder.join("3-disco.json"), "estragado").unwrap();
        store.set_note(1, Part::Memory, " Driver novo ").unwrap();
        assert!(store.set_note(1, Part::Disk, "x").is_err());

        let list = store.list().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], second);
        assert_eq!(list[1].note, "Driver novo");
        fs::remove_dir_all(folder).unwrap();
    }
}
