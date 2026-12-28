//! Leva do serviço até o app as leituras que vieram depois da temperatura do processador.
//!
//! O serviço e o app podem ser de versões diferentes. Aqui cada mensagem é uma linha de JSON:
//! o que um lado não conhece é ignorado, e o que falta fica sem leitura.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::board::BoardReader;
use crate::cpu_driver::CpuDriver;
use crate::link;
use crate::model::BoardSample;

const PIPE: &str = r"\\.\pipe\CoolheadMais";
const INTERVAL: Duration = Duration::from_secs(1);
/// Uma leitura mais velha que isto não é mais "agora".
const FRESH: Duration = Duration::from_secs(4);
/// Uma mensagem maior que isto não é do Coolhead.
const LINE_MAX: u64 = 64 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct More {
    pub cpu_max_c: Option<f64>,
    pub board: Option<BoardSample>,
}

/// Lado do serviço.
pub fn serve() -> std::io::Result<()> {
    link::serve(PIPE, 16 * 1024, |pipe| {
        let cpu_max_c = CpuDriver::open().temperature_max_c();
        let mut board = BoardReader::open();
        send(pipe, || More {
            cpu_max_c,
            board: Some(board.sample()),
        })
    })
}

/// Manda uma leitura por intervalo até o app sair.
fn send(mut pipe: &File, mut read: impl FnMut() -> More) -> std::io::Result<()> {
    loop {
        let mut line = serde_json::to_vec(&read())?;
        line.push(b'\n');
        pipe.write_all(&line)?;
        std::thread::sleep(INTERVAL);
    }
}

type Latest = Mutex<Option<(Instant, More)>>;

/// Lado do app. Tenta de novo sozinho, então a leitura aparece logo que o serviço é ligado.
pub struct MoreLink(Arc<Latest>);

impl MoreLink {
    pub fn new() -> Self {
        Self::to(PIPE)
    }

    fn to(name: &'static str) -> Self {
        let latest = Arc::new(Latest::default());
        let shared = Arc::downgrade(&latest);
        std::thread::spawn(move || {
            while shared.strong_count() > 0 {
                receive(name, &shared);
                std::thread::sleep(link::RETRY);
            }
        });
        Self(latest)
    }

    pub fn latest(&self) -> Option<More> {
        let latest = self.0.lock().unwrap();
        let (at, more) = latest.as_ref()?;
        (at.elapsed() < FRESH).then(|| more.clone())
    }
}

/// Volta quando o serviço para ou quando ninguém mais quer as leituras.
fn receive(name: &str, shared: &Weak<Latest>) {
    let Ok(pipe) = link::connect(name) else {
        return;
    };
    let mut pipe = BufReader::new(pipe);
    while let Some(more) = next(&mut pipe) {
        let Some(latest) = shared.upgrade() else {
            return;
        };
        *latest.lock().unwrap() = Some((Instant::now(), more));
    }
}

fn next(pipe: &mut impl BufRead) -> Option<More> {
    let mut line = Vec::new();
    pipe.take(LINE_MAX).read_until(b'\n', &mut line).ok()?;
    serde_json::from_slice(line.strip_suffix(b"\n")?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoardReading, BoardState};

    fn parse(text: &str) -> Option<More> {
        next(&mut text.as_bytes())
    }

    #[test]
    fn other_versions_are_understood() {
        assert_eq!(parse("{}\n"), Some(More::default()));
        let newer = r#"{"novo":1,"board":{"state":"other_reason","fans":[{"name":"Ventoinha 1","value":null,"x":2}]}}"#;
        let board = parse(&format!("{newer}\n")).unwrap().board.unwrap();
        // Um motivo que este app não conhece.
        assert_eq!(board.state, BoardState::Failed);
        assert_eq!(board.fans[0].value, None);
    }

    #[test]
    fn broken_messages_are_refused() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("lixo\n"), None);
        assert_eq!(parse("{}"), None);
        assert_eq!(parse(&" ".repeat(LINE_MAX as usize + 1)), None);
    }

    #[test]
    fn app_reads_the_service_and_notices_when_it_stops() {
        const NAME: &str = r"\\.\pipe\CoolheadTesteMais";
        let sent = More {
            cpu_max_c: Some(100.0),
            board: Some(BoardSample {
                state: BoardState::Ready,
                chip: Some("Chip".to_string()),
                fans: vec![BoardReading {
                    name: "Ventoinha 1".to_string(),
                    value: Some(0.0),
                }],
                ..Default::default()
            }),
        };
        let link = MoreLink::to(NAME);
        assert_eq!(link.latest(), None);
        let message = sent.clone();
        link::serve(NAME, 1024, move |mut pipe| {
            let mut line = serde_json::to_vec(&message)?;
            line.push(b'\n');
            pipe.write_all(&line)?;
            // Fica mudo.
            std::thread::sleep(Duration::from_secs(60));
            Ok(())
        })
        .unwrap();
        let wait_for = |expected: Option<More>| {
            let start = Instant::now();
            while link.latest() != expected {
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        wait_for(Some(sent));
        wait_for(None);
    }
}
