//! Quem mais usou o processador enquanto a pessoa jogava. Só lê, e fica só na memória.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use pcmon_core::{AppSample, AppsReader, key, same_program};
use pcmon_tweaks::off_limits::OffLimits;
use serde::Serialize;
use tauri::State;

use crate::game_mode::{GameMode, Named, can_close};

const EVERY: Duration = Duration::from_secs(10);
/// Um minuto de jogo na frente. Com menos, um programa que acabou de abrir enganaria.
const ENOUGH: u32 = 6;
const SHOWN: usize = 4;
/// Parte do processador inteiro. Abaixo disso não faz falta ao jogo.
const LEAST_PCT: f64 = 1.0;

struct Used {
    name: String,
    cpu_sum: f64,
    window: bool,
    memory_bytes: Option<u64>,
}

struct Seen {
    game: Named,
    samples: u32,
    /// Pelo caminho sem diferença de maiúsculas.
    programs: HashMap<String, (PathBuf, Used)>,
}

#[derive(Default)]
struct Record {
    seen: Option<Seen>,
    /// O jogo estava na frente na leitura anterior: a média de agora é toda dele.
    in_front: Option<PathBuf>,
}

#[derive(Default)]
pub struct Background(Mutex<Record>);

#[derive(Serialize)]
pub struct Heavy {
    path: PathBuf,
    name: String,
    /// Média no jogo, em parte do processador inteiro.
    cpu_pct: f64,
    memory_bytes: Option<u64>,
    /// Dá para pôr na lista do Modo Jogo.
    can_close: bool,
}

#[derive(Serialize)]
pub struct InGame {
    game: String,
    programs: Vec<Heavy>,
}

pub fn open(mode: Arc<GameMode>) -> Arc<Background> {
    let background = Arc::new(Background::default());
    let worker = Arc::clone(&background);
    // Não segura nada que precise ser devolvido: acaba junto com o app.
    std::thread::spawn(move || {
        let mut reader = None;
        loop {
            let games = mode.open_games();
            if games.is_empty() {
                reader = None;
                worker.lock().in_front = None;
            } else if let Some(apps) = &mut reader {
                let apps: &mut AppsReader = apps;
                if let Ok(apps) = apps.sample(true) {
                    worker.lock().add(&games, apps);
                }
            } else {
                reader = AppsReader::new().ok();
            }
            std::thread::sleep(EVERY);
        }
    });
    background
}

impl Background {
    fn lock(&self) -> MutexGuard<'_, Record> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

/// O jogo e, de cada programa, onde fica, o que usou e a média do processador.
type Busiest<'a> = (String, Vec<(PathBuf, &'a Used, f64)>);

impl Record {
    fn add(&mut self, games: &[Named], apps: Vec<AppSample>) {
        let front = apps
            .iter()
            .find(|app| app.focused)
            .and_then(|app| app.path.as_ref())
            .and_then(|path| games.iter().find(|game| same_program(&game.path, path)));
        let before = std::mem::replace(&mut self.in_front, front.map(|game| game.path.clone()));
        let Some(game) = front.filter(|game| before.as_ref() == Some(&game.path)) else {
            return;
        };
        if self.seen.as_ref().is_none_or(|seen| seen.game != *game) {
            self.seen = Some(Seen {
                game: game.clone(),
                samples: 0,
                programs: HashMap::new(),
            });
        }
        let seen = self.seen.as_mut().expect("acabou de ser posto");
        seen.samples += 1;
        for app in apps {
            let (Some(path), Some(cpu)) = (app.path, app.cpu_pct) else {
                continue;
            };
            if games.iter().any(|game| same_program(&game.path, &path)) {
                continue;
            }
            let (_, used) = seen.programs.entry(key(&path)).or_insert_with(|| {
                let used = Used {
                    name: app.name,
                    cpu_sum: 0.0,
                    window: false,
                    memory_bytes: None,
                };
                (path, used)
            });
            used.cpu_sum += cpu;
            used.window |= app.windows > 0;
            used.memory_bytes = app.memory_bytes;
        }
    }

    /// Os que mais usaram, do maior para o menor. `None`: ainda não há 1 minuto de jogo.
    fn heavy(&self, own: &str) -> Option<Busiest<'_>> {
        let seen = self.seen.as_ref().filter(|seen| seen.samples >= ENOUGH)?;
        let mut list: Vec<_> = seen
            .programs
            .iter()
            .filter(|(key, _)| !key.starts_with(own))
            .map(|(_, (path, used))| (path.clone(), used, used.cpu_sum / f64::from(seen.samples)))
            .filter(|(_, _, cpu)| *cpu >= LEAST_PCT)
            .collect();
        list.sort_by(|a, b| b.2.total_cmp(&a.2));
        list.truncate(SHOWN);
        Some((seen.game.name.clone(), list))
    }
}

/// `None`: ainda não há leitura de um jogo.
#[tauri::command]
pub async fn background_info(
    background: State<'_, Arc<Background>>,
) -> Result<Option<InGame>, String> {
    let background = Arc::clone(&background);
    tauri::async_runtime::spawn_blocking(move || {
        let own = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(format!(r"{}\", key(exe.parent()?))))
            .unwrap_or_else(|| "?".into());
        let limits = OffLimits::read();
        let state = background.lock();
        let (game, list) = state.heavy(&own)?;
        let programs = list.into_iter().map(|(path, used, cpu_pct)| Heavy {
            can_close: used.window && can_close(&path, &limits),
            path,
            name: used.name.clone(),
            cpu_pct,
            memory_bytes: used.memory_bytes,
        });
        Some(InGame {
            game,
            programs: programs.collect(),
        })
    })
    .await
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use pcmon_core::AppKind;

    use super::*;

    fn app(name: &str, cpu: f64, focused: bool) -> AppSample {
        AppSample {
            name: name.into(),
            path: Some(PathBuf::from(format!(r"C:\Exemplo\{name}.exe"))),
            kind: AppKind::App,
            pid: 1,
            windows: 1,
            minimized: false,
            focused,
            cpu_pct: Some(cpu),
            memory_bytes: Some(1),
            gpu_pct: None,
        }
    }

    fn game() -> [Named; 1] {
        [Named {
            path: r"c:\exemplo\JOGO.exe".into(),
            name: "Jogo".into(),
        }]
    }

    fn round(playing: bool, browser: f64) -> Vec<AppSample> {
        vec![
            app("jogo", 40.0, playing),
            app("navegador", browser, !playing),
            app("relogio", 0.2, false),
            app("monitor", 9.0, false),
        ]
    }

    #[test]
    fn only_the_time_with_the_game_in_front_counts() {
        let mut state = Record::default();
        // Acabou de abrir: parte desta média é de antes do jogo.
        state.add(&game(), round(true, 90.0));
        for _ in 0..5 {
            state.add(&game(), round(true, 6.0));
        }
        assert!(state.heavy(r"c:\coolhead\").is_none());
        // Saiu do jogo e voltou: nem uma nem outra contam.
        state.add(&game(), round(false, 90.0));
        state.add(&game(), round(true, 90.0));
        state.add(&game(), round(true, 12.0));
        let (name, list) = state.heavy(r"c:\exemplo\monitor").unwrap();
        assert_eq!((name.as_str(), list.len()), ("Jogo", 1));
        assert_eq!(list[0].1.name, "navegador");
        assert!((list[0].2 - 7.0).abs() < 0.01);
    }

    #[test]
    fn another_game_starts_over() {
        let mut state = Record::default();
        for _ in 0..8 {
            state.add(&game(), round(true, 6.0));
        }
        assert!(state.heavy("?").is_some());
        let other = [Named {
            path: r"C:\Exemplo\navegador.exe".into(),
            name: "Outro".into(),
        }];
        for _ in 0..2 {
            state.add(&other, round(false, 6.0));
        }
        assert!(state.heavy("?").is_none());
    }
}
