//! Coloca o overlay no "jogo" de teste e confere os pixels. Antes: `cargo build -p pcmon-ingame
//! --lib --example alvo`. Com `COOLHEAD_TELA_CHEIA=1`, testa em tela cheia exclusiva.
//!
//! `COOLHEAD_ESTILO` (`line`, `compact`, `text`, `full` ou `bar`) e `COOLHEAD_FUNDO` (0 a 100) mudam
//! a aparência, `COOLHEAD_TAMANHO` (em %) e `COOLHEAD_FAHRENHEIT=1` também, `COOLHEAD_LIVRE=1` deixa
//! o jogo passar de 100 FPS, `COOLHEAD_ZERAR=1` zera a média perto do fim e `COOLHEAD_SEGUNDOS` deixa o overlay
//! mais tempo. `COOLHEAD_TUDO=1` liga todos os itens do estilo.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use pcmon_overlay::{MemoryReadings, Metric, PanelState, PartReadings, Readings};

#[test]
#[ignore = "precisa da DLL compilada e de placa de vídeo"]
fn panel_appears_and_leaves() {
    let exe = std::env::current_exe().unwrap();
    let debug: PathBuf = exe
        .ancestors()
        .find(|folder| folder.join("coolhead_ingame.dll").is_file())
        .expect("compile a DLL antes")
        .into();
    let fullscreen = std::env::var_os("COOLHEAD_TELA_CHEIA").is_some();
    let mut game = Command::new(debug.join(r"examples\alvo.exe"));
    let seconds: u32 =
        std::env::var("COOLHEAD_SEGUNDOS").map_or(4, |text| text.parse().expect("segundos"));
    game.arg((seconds + 5).to_string()).stdout(Stdio::piped());
    if fullscreen {
        // Sem isto, o Windows troca a exclusiva por "tela cheia otimizada". Vale só neste processo.
        game.arg("--tela-cheia")
            .env("__COMPAT_LAYER", "DISABLEDXMAXIMIZEDWINDOWEDMODE");
    }
    let mut game = game.spawn().unwrap();
    let output = BufReader::new(game.stdout.take().unwrap());
    let (started, start) = std::sync::mpsc::channel();
    let lines = std::thread::spawn(move || {
        let lines = output.lines().map_while(Result::ok);
        lines.inspect(|_| _ = started.send(())).collect::<Vec<_>>()
    });

    start
        .recv_timeout(Duration::from_secs(25))
        .expect("o jogo não abriu; em tela cheia, a janela dele precisa estar na frente");
    std::thread::sleep(Duration::from_secs(1));
    let panel = pcmon_overlay::attach(game.id(), &debug.join("coolhead_ingame.dll")).unwrap();
    const GB: f64 = (1u64 << 30) as f64;
    let part = |temperature, usage, clock, power| PartReadings {
        temperature_c: Some(temperature),
        temperature_max_c: Some(87.0),
        usage_pct: Some(usage),
        clock_mhz: Some(clock),
        power_w: Some(power),
    };
    let memory = |used, total| MemoryReadings {
        used_bytes: Some(used * GB),
        total_bytes: Some(total * GB),
    };
    let mut state = PanelState {
        readings: Readings {
            cpu: part(71.0, 48.0, 4_600.0, 82.0),
            gpu: part(87.0, 94.0, 2_700.0, 212.0),
            vram: memory(9.1, 12.0),
            memory: memory(22.7, 32.0),
        },
        ..Default::default()
    };
    if let Ok(style) = std::env::var("COOLHEAD_ESTILO") {
        state.config.style = serde_json::from_value(style.into()).expect("estilo");
    }
    if std::env::var_os("COOLHEAD_TUDO").is_some() {
        let style = state.config.style;
        state.config.items.insert(style, Metric::ALL.to_vec());
    }
    if let Ok(opacity) = std::env::var("COOLHEAD_FUNDO") {
        state.config.opacity_pct = opacity.parse().expect("fundo");
    }
    state.config.fahrenheit = std::env::var_os("COOLHEAD_FAHRENHEIT").is_some();
    let scale: u16 =
        std::env::var("COOLHEAD_TAMANHO").map_or(100, |text| text.parse().expect("tamanho"));
    let reset = std::env::var_os("COOLHEAD_ZERAR").is_some();
    for second in 0..seconds {
        // Tamanho novo refaz as letras com o jogo rodando.
        state.config.scale_pct = if second == 0 { 200 } else { scale };
        state.reset = u32::from(reset && second + 2 >= seconds);
        panel.set(&state).unwrap();
        std::thread::sleep(Duration::from_secs(1));
    }
    assert!(panel.is_drawing(), "o painel não avisou que desenhou");
    drop(panel);

    assert!(game.wait().unwrap().success(), "o jogo caiu");
    let lines = lines.join().unwrap();
    println!("{lines:#?}");
    let pixels: Vec<usize> = lines
        .iter()
        .map(|line| {
            let value = line.strip_prefix("pixels=").unwrap();
            value.split(' ').next().unwrap().parse().unwrap()
        })
        .collect();
    assert_eq!(pixels[0], 0);
    assert!(pixels.iter().any(|count| *count > 500), "não apareceu");
    assert_eq!(*pixels.last().unwrap(), 0, "não saiu");
    if fullscreen {
        assert!(lines.iter().all(|line| line.ends_with("exclusiva=true")));
    }
}
