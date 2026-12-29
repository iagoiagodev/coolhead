//! Uma gravação aberta na tela, o antes e depois entre duas e o arquivo CSV.

use std::sync::Arc;

use pcmon_core::{Comparison, Session, SessionReading, SessionSummary, compare, write_csv};
use serde::Serialize;
use tauri::State;
use tauri::ipc::Response;

use crate::sessions::Sessions;

/// Pontos de cada curva: mais que isso não cabe na largura da tela.
const POINTS: usize = 356;
/// Com menos tempo, um FPS solto não diz nada.
const SHORTEST_FPS_S: f64 = 1.0;
const LONGEST_NOTE: usize = 60;

/// Segundo da gravação e valor. Sem leitura é `None`.
type Curve = Vec<(f64, Option<f64>)>;

#[derive(Debug, Serialize)]
pub struct Opened {
    #[serde(flatten)]
    summary: SessionSummary,
    marks_s: Vec<f64>,
    /// O quadro mais lento de cada pedaço, para nenhum engasgo sumir.
    frame_ms: Curve,
    fps: Curve,
    cpu_temperature_c: Curve,
    gpu_temperature_c: Curve,
    cpu_usage_pct: Curve,
    gpu_usage_pct: Curve,
}

impl Opened {
    fn new(session: Session) -> Self {
        let readings = |pick: fn(&SessionReading) -> Option<f64>| averages(&session.readings, pick);
        Self {
            frame_ms: slowest(&session),
            fps: fps(&session),
            cpu_temperature_c: readings(|reading| reading.cpu_temperature_c),
            gpu_temperature_c: readings(|reading| reading.gpu_temperature_c),
            cpu_usage_pct: readings(|reading| reading.cpu_usage_pct),
            gpu_usage_pct: readings(|reading| reading.gpu_usage_pct),
            marks_s: session.marks_s,
            summary: session.summary,
        }
    }
}

fn slowest(session: &Session) -> Curve {
    let size = session.frame_ms.len().div_ceil(POINTS).max(1);
    let times = session.frame_at_s.chunks(size);
    times
        .zip(session.frame_ms.chunks(size))
        .filter_map(|(at, ms)| {
            let (at, ms) = at.iter().zip(ms).max_by(|a, b| a.1.total_cmp(b.1))?;
            Some((f64::from(*at), Some(f64::from(*ms))))
        })
        .collect()
}

/// Quadros por segundo em cada pedaço. Pedaço sem nenhum quadro fica vazio.
fn fps(session: &Session) -> Curve {
    let duration = session.summary.duration_s;
    let step = (duration / POINTS as f64).max(SHORTEST_FPS_S);
    // O resto do fim, menor que um pedaço, não vira ponto.
    let count = (duration / step + 1e-6) as usize;
    let mut pieces = vec![(0_u32, 0.0_f64); count];
    for (at, ms) in session.frame_at_s.iter().zip(&session.frame_ms) {
        if let Some((frames, total)) = pieces.get_mut((f64::from(*at) / step) as usize) {
            *frames += 1;
            *total += f64::from(*ms);
        }
    }
    let value =
        |(frames, total): (u32, f64)| (total > 0.0).then(|| 1_000.0 * f64::from(frames) / total);
    pieces
        .into_iter()
        .enumerate()
        .map(|(index, piece)| ((index as f64 + 0.5) * step, value(piece)))
        .collect()
}

fn averages(readings: &[SessionReading], pick: fn(&SessionReading) -> Option<f64>) -> Curve {
    readings
        .chunks(readings.len().div_ceil(POINTS).max(1))
        .map(|chunk| {
            let values: Vec<f64> = chunk.iter().filter_map(pick).collect();
            let average = values.iter().sum::<f64>() / values.len() as f64;
            (chunk[0].at_s, (!values.is_empty()).then_some(average))
        })
        .collect()
}

#[derive(Debug, Serialize)]
pub struct BeforeAfter {
    before: Opened,
    after: Opened,
    change: Comparison,
}

type Answer<T> = Result<T, String>;

fn load(sessions: &Sessions, id: u64) -> Answer<Session> {
    let missing = |_| "Não achei o arquivo desta gravação.".to_owned();
    sessions.store.load(id).map_err(missing)
}

#[tauri::command(async)]
pub fn open_recording(sessions: State<Arc<Sessions>>, id: u64) -> Answer<Opened> {
    load(&sessions, id).map(Opened::new)
}

#[tauri::command(async)]
pub fn compare_recordings(
    sessions: State<Arc<Sessions>>,
    before: u64,
    after: u64,
) -> Answer<BeforeAfter> {
    let (before, after) = (load(&sessions, before)?, load(&sessions, after)?);
    let change = compare(&before.summary, &after.summary)
        .map_err(|_| "As duas gravações precisam ser do mesmo jogo.")?;
    Ok(BeforeAfter {
        before: Opened::new(before),
        after: Opened::new(after),
        change,
    })
}

#[tauri::command(async)]
pub fn set_recording_note(sessions: State<Arc<Sessions>>, id: u64, note: &str) -> Answer<()> {
    let note: String = note.chars().take(LONGEST_NOTE).collect();
    sessions
        .set_note(id, &note)
        .map_err(|_| "Não consegui salvar a anotação.".into())
}

/// O texto do arquivo. Quem escolhe onde salvar é a pessoa, na janela.
#[tauri::command(async)]
pub fn recording_csv(sessions: State<Arc<Sessions>>, id: u64) -> Answer<Response> {
    let mut text = Vec::new();
    write_csv(&load(&sessions, id)?, &mut text).map_err(|_| "Não consegui montar o arquivo.")?;
    Ok(Response::new(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `seconds` a 100 FPS, com um quadro de 90 ms no meio.
    fn session(seconds: usize) -> Session {
        let frames = seconds * 100;
        let mut frame_ms = vec![10.0_f32; frames];
        frame_ms[frames / 2] = 90.0;
        let at: Vec<f32> = (0..frames).map(|frame| frame as f32 / 100.0).collect();
        let readings: Vec<_> = (0..seconds)
            .map(|second| {
                let gpu = (second % 2 == 0).then_some(60.0);
                json!({ "at_s": second as f64, "gpu_temperature_c": gpu })
            })
            .collect();
        serde_json::from_value(json!({
            "id": 1,
            "game": { "name": "Jogo", "path": null },
            "pc": {},
            "duration_s": seconds as f64,
            "end": "stopped",
            "stats": { "frames": frames, "average_fps": 100.0 },
            "frame_at_s": at,
            "frame_ms": frame_ms,
            "readings": readings,
            "marks_s": [2.5],
        }))
        .unwrap()
    }

    #[test]
    fn the_curves_stay_small_and_keep_the_stutter() {
        let opened = Opened::new(session(1_000));
        for curve in [&opened.frame_ms, &opened.fps, &opened.gpu_temperature_c] {
            assert!((300..=POINTS).contains(&curve.len()), "{}", curve.len());
            assert!(curve.is_sorted_by_key(|(at, _)| *at));
        }
        let slow = |curve: &Curve| curve.iter().filter(|(_, ms)| *ms == Some(90.0)).count();
        assert_eq!(slow(&opened.frame_ms), 1);
        // Metade das leituras faltou: a média é das que vieram.
        assert!(
            opened
                .gpu_temperature_c
                .iter()
                .all(|(_, c)| *c == Some(60.0))
        );
        assert!(opened.cpu_temperature_c.iter().all(|(_, c)| c.is_none()));
    }

    #[test]
    fn a_short_recording_has_one_point_a_second() {
        let opened = Opened::new(session(5));
        assert_eq!(opened.fps.len(), 5);
        assert_eq!(opened.fps[0], (0.5, Some(100.0)));
        assert_eq!(opened.gpu_temperature_c[1], (1.0, None));
        assert_eq!(opened.marks_s, [2.5]);
    }

    #[test]
    fn a_pause_is_a_hole_and_not_zero() {
        let mut session = session(5);
        let kept: Vec<usize> = (0..500)
            .filter(|frame| !(200..300).contains(frame))
            .collect();
        session.frame_at_s = kept
            .iter()
            .map(|frame| session.frame_at_s[*frame])
            .collect();
        session.frame_ms = kept.iter().map(|frame| session.frame_ms[*frame]).collect();
        assert_eq!(Opened::new(session).fps[2].1, None);
    }
}
