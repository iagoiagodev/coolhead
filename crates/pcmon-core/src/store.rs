//! Gravações salvas no PC, um arquivo JSON por sessão.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::session::{Session, SessionSummary};

pub struct SessionStore {
    folder: PathBuf,
}

impl SessionStore {
    pub fn open(folder: impl Into<PathBuf>) -> Result<Self> {
        let folder = folder.into();
        fs::create_dir_all(&folder).with_context(|| format!("criar {}", folder.display()))?;
        Ok(Self { folder })
    }

    pub fn save(&self, session: &Session) -> Result<()> {
        let path = self.path(session.summary.id);
        write_whole(&path, |file| Ok(serde_json::to_writer(file, session)?))
    }

    pub fn load(&self, id: u64) -> Result<Session> {
        read(&self.path(id))
    }

    /// Da mais nova para a mais antiga. Arquivo estragado fica de fora e não some do disco.
    pub fn list(&self) -> Result<Vec<SessionSummary>> {
        let mut sessions: Vec<SessionSummary> = fs::read_dir(&self.folder)?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .filter_map(|path| read(&path).ok())
            .collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.id));
        Ok(sessions)
    }

    pub fn set_note(&self, id: u64, note: &str) -> Result<()> {
        let mut session = self.load(id)?;
        note.trim().clone_into(&mut session.summary.note);
        self.save(&session)
    }

    pub fn delete(&self, id: u64) -> Result<()> {
        let path = self.path(id);
        fs::remove_file(&path).with_context(|| format!("apagar {}", path.display()))
    }

    fn path(&self, id: u64) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }
}

/// Uma linha por quadro, com a última leitura dos sensores até ali.
pub fn export_csv(session: &Session, path: &Path) -> Result<()> {
    write_whole(path, |file| {
        writeln!(
            file,
            "segundo,tempo_quadro_ms,cpu_uso_pct,cpu_temp_c,cpu_clock_mhz,gpu_uso_pct,gpu_temp_c,gpu_clock_mhz"
        )?;
        let mut readings = session.readings.iter().peekable();
        let mut current = None;
        for (at, ms) in session.frame_at_s.iter().zip(&session.frame_ms) {
            while let Some(reading) = readings.next_if(|r| r.at_s <= f64::from(*at)) {
                current = Some(reading);
            }
            write!(file, "{at:.4},{ms:.4}")?;
            for value in [
                current.and_then(|r| r.cpu_usage_pct),
                current.and_then(|r| r.cpu_temperature_c),
                current.and_then(|r| r.cpu_clock_mhz),
                current.and_then(|r| r.gpu_usage_pct),
                current.and_then(|r| r.gpu_temperature_c),
                current.and_then(|r| r.gpu_clock_mhz),
            ] {
                match value {
                    Some(value) => write!(file, ",{value:.1}")?,
                    None => write!(file, ",")?,
                }
            }
            writeln!(file)?;
        }
        Ok(())
    })
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("abrir {}", path.display()))?;
    serde_json::from_reader(BufReader::new(file)).with_context(|| format!("ler {}", path.display()))
}

/// Configurações salvas. `None` se ainda não existem ou se o arquivo estragou.
pub fn load_settings<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    read(path).ok()
}

pub fn save_settings(path: &Path, settings: &impl serde::Serialize) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    write_whole(path, |file| {
        Ok(serde_json::to_writer_pretty(file, settings)?)
    })
}

/// Escreve ao lado e troca no fim: se o PC desligar no meio, o arquivo antigo continua inteiro.
fn write_whole(path: &Path, write: impl FnOnce(&mut BufWriter<File>) -> Result<()>) -> Result<()> {
    let partial = path.with_extension("parcial");
    let mut file = BufWriter::new(
        File::create(&partial).with_context(|| format!("criar {}", partial.display()))?,
    );
    write(&mut file)?;
    file.into_inner()?.sync_all()?;
    fs::rename(&partial, path).with_context(|| format!("salvar {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_survive_the_disk() {
        let folder = std::env::temp_dir().join(format!("coolhead-teste-{}", std::process::id()));
        let store = SessionStore::open(&folder).unwrap();
        let first = crate::session::tests::session();
        let mut second = first.clone();
        second.summary.id = 2;
        store.save(&first).unwrap();
        store.save(&second).unwrap();
        fs::write(folder.join("3.json"), "estragado").unwrap();

        store.set_note(1, " gráficos no alto ").unwrap();
        let list = store.list().unwrap();
        assert_eq!(list.iter().map(|s| s.id).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(list[1].note, "gráficos no alto");
        assert_eq!(store.load(2).unwrap(), second);

        let csv = folder.join("a.csv");
        export_csv(&first, &csv).unwrap();
        let text = fs::read_to_string(csv).unwrap();
        assert_eq!(text.lines().count(), 10_001);
        // Antes da primeira leitura e sem sensor de CPU, os campos ficam vazios.
        assert!(text.lines().nth(1).unwrap().ends_with(",,,,,,"));
        assert!(text.lines().last().unwrap().ends_with(",,,,,70.0,"));

        store.delete(2).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
