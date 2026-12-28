//! Coloca o overlay nos "jogos" de teste e confere os pixels. Antes: `cargo build -p pcmon-ingame
//! --lib --examples`. Uma parte por vez: `cargo test -p pcmon-ingame -- --ignored --test-threads 1
//! dx12`, por exemplo. Com `COOLHEAD_TELA_CHEIA=1`, exige tela cheia exclusiva de verdade.
//!
//! `COOLHEAD_ESTILO` (`line`, `compact`, `text`, `full` ou `bar`) e `COOLHEAD_FUNDO` (0 a 100) mudam
//! a aparência, `COOLHEAD_TAMANHO` (em %) e `COOLHEAD_FAHRENHEIT=1` também, `COOLHEAD_LIVRE=1` deixa
//! o jogo passar de 100 FPS, `COOLHEAD_ZERAR=1` zera a média perto do fim e `COOLHEAD_SEGUNDOS` deixa o overlay
//! mais tempo. `COOLHEAD_TUDO=1` liga todos os itens do estilo.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pcmon_overlay::{MemoryReadings, Metric, PanelState, PanelWriter, PartReadings, Readings};

/// Fora do "jogo", ninguém espera mais do que isto por ele.
const GAME_LIMIT: Duration = Duration::from_secs(60);

macro_rules! games {
    ($($name:ident: $exe:literal,)*) => {$(
        mod $name {
            #[test]
            #[ignore = "precisa da DLL compilada, e só em máquina de teste"]
            fn appears_and_leaves() {
                let fullscreen = std::env::var_os("COOLHEAD_TELA_CHEIA").is_some();
                super::appears_and_leaves($exe, if fullscreen { &["--tela-cheia"] } else { &[] });
            }
            #[test]
            #[ignore = "precisa da DLL compilada, e só em máquina de teste"]
            fn survives_resizing() {
                super::appears_and_leaves($exe, &["--redimensionar"]);
            }
            #[test]
            #[ignore = "precisa da DLL compilada, e só em máquina de teste"]
            fn works_in_fullscreen() {
                super::appears_and_leaves($exe, &["--tela-cheia"]);
            }
            #[test]
            #[ignore = "precisa da DLL compilada, e só em máquina de teste"]
            fn survives_losing_the_card() {
                super::appears_and_leaves($exe, &["--recriar"]);
            }
            #[test]
            #[ignore = "precisa da DLL compilada, e só em máquina de teste"]
            fn enters_twice() {
                super::enters_twice($exe);
            }
            #[test]
            #[ignore = "precisa da DLL compilada, e só em máquina de teste"]
            fn game_crash_is_noticed() {
                super::game_crash_is_noticed($exe);
            }
            #[test]
            #[ignore = "precisa da DLL compilada, e só em máquina de teste"]
            fn leaves_when_coolhead_stops() {
                super::leaves_when_coolhead_stops($exe);
            }
        }
    )*};
}

games! {
    dx11: "alvo",
    dx12: "alvo12",
    vulkan: "alvovk",
}

struct Game {
    process: Child,
    folder: PathBuf,
    ready: Receiver<()>,
    lines: JoinHandle<Vec<String>>,
}

impl Game {
    fn open(exe: &str, seconds: u32, args: &[&str]) -> Self {
        let test = std::env::current_exe().unwrap();
        let folder: PathBuf = test
            .ancestors()
            .find(|folder| folder.join("coolhead_ingame.dll").is_file())
            .expect("compile a DLL antes")
            .into();
        let mut process = Command::new(folder.join("examples").join(exe).with_extension("exe"));
        process.arg(seconds.to_string()).args(args);
        if args.contains(&"--tela-cheia") {
            // Sem isto, o Windows troca a exclusiva por "tela cheia otimizada". Vale só neste processo.
            process.env("__COMPAT_LAYER", "DISABLEDXMAXIMIZEDWINDOWEDMODE");
        }
        let mut process = process.stdout(Stdio::piped()).spawn().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let (started, ready) = std::sync::mpsc::channel();
        let lines = std::thread::spawn(move || {
            let lines = output.lines().map_while(Result::ok);
            lines.inspect(|_| _ = started.send(())).collect()
        });
        let game = Self {
            process,
            folder,
            ready,
            lines,
        };
        (game.ready)
            .recv_timeout(Duration::from_secs(25))
            .expect("o jogo não abriu");
        std::thread::sleep(Duration::from_secs(1));
        game
    }

    fn attach(&self) -> PanelWriter {
        let dll = self.folder.join("coolhead_ingame.dll");
        pcmon_overlay::attach(self.process.id(), &dll).unwrap()
    }

    /// Espera fechar. Devolve se fechou bem e os pixels mudados em cada segundo.
    fn finish(mut self) -> (bool, Vec<usize>, Vec<String>) {
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                break status;
            }
            if start.elapsed() > GAME_LIMIT {
                self.process.kill().unwrap();
                panic!("o jogo travou");
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let lines = self.lines.join().unwrap();
        println!("{status}: {lines:#?}");
        let pixels = lines.iter().filter_map(|line| {
            let value = line.strip_prefix("pixels=")?;
            value.split(' ').next()?.parse().ok()
        });
        assert!(
            !lines.iter().any(|line| line.contains("VUID")),
            "a camada de conferência do Vulkan achou erro"
        );
        (status.success(), pixels.collect(), lines)
    }
}

fn check_came_and_left(pixels: &[usize]) {
    assert_eq!(pixels[0], 0);
    assert!(pixels.iter().any(|count| *count > 500), "não apareceu");
    assert_eq!(*pixels.last().unwrap(), 0, "não saiu");
}

fn appears_and_leaves(exe: &str, args: &[&str]) {
    let changes = args.contains(&"--redimensionar") || args.contains(&"--recriar");
    let seconds: u32 = std::env::var("COOLHEAD_SEGUNDOS")
        .map_or(if changes { 8 } else { 4 }, |text| {
            text.parse().expect("segundos")
        });
    let game = Game::open(exe, seconds + 5, args);
    let panel = game.attach();
    let mut state = example();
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
    let drawing = panel.is_drawing();
    drop(panel);

    let (fine, pixels, lines) = game.finish();
    assert!(fine, "o jogo caiu");
    assert!(drawing, "o painel não avisou que desenhou");
    check_came_and_left(&pixels);
    if changes {
        // Um segundo antes de sair, bem depois da mudança.
        let late = &pixels[pixels.len().saturating_sub(5)..];
        assert!(late.iter().any(|count| *count > 500), "não voltou");
    }
    if std::env::var_os("COOLHEAD_TELA_CHEIA").is_some() {
        assert!(lines.iter().all(|line| line.contains("exclusiva=true")));
    }
}

fn enters_twice(exe: &str) {
    let game = Game::open(exe, 14, &[]);
    for _ in 0..2 {
        let panel = game.attach();
        panel.set(&example()).unwrap();
        std::thread::sleep(Duration::from_secs(3));
        assert!(panel.is_drawing(), "o painel não avisou que desenhou");
        drop(panel);
        std::thread::sleep(Duration::from_secs(3));
    }
    let (fine, pixels, _) = game.finish();
    assert!(fine, "o jogo caiu");
    check_came_and_left(&pixels);
    let shown: Vec<bool> = pixels.iter().map(|count| *count > 500).collect();
    let entries = shown.windows(2).filter(|pair| !pair[0] && pair[1]).count();
    assert_eq!(entries, 2, "não entrou as duas vezes");
}

/// O Coolhead não pode cair nem travar junto.
fn game_crash_is_noticed(exe: &str) {
    let game = Game::open(exe, 20, &["--cair"]);
    let panel = game.attach();
    for _ in 0..5 {
        panel.set(&example()).unwrap();
        std::thread::sleep(Duration::from_secs(1));
    }
    assert!(!panel.is_drawing(), "diz que ainda desenha");
    drop(panel);
    let (fine, pixels, _) = game.finish();
    assert!(!fine);
    assert!(pixels.iter().any(|count| *count > 500), "não apareceu");
}

/// Como se o Coolhead travasse: o painel existe, mas ninguém manda mais nada.
fn leaves_when_coolhead_stops(exe: &str) {
    let game = Game::open(exe, 14, &[]);
    let panel = game.attach();
    for _ in 0..3 {
        panel.set(&example()).unwrap();
        std::thread::sleep(Duration::from_secs(1));
    }
    assert!(panel.is_drawing(), "o painel não avisou que desenhou");
    let (fine, pixels, _) = game.finish();
    drop(panel);
    assert!(fine, "o jogo caiu");
    check_came_and_left(&pixels);
}

fn example() -> PanelState {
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
    state
}
