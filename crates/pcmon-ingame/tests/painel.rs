//! Coloca o painel no "jogo" de teste e confere os pixels. Antes: `cargo build -p pcmon-ingame
//! --lib --example alvo`. Com `COOLHEAD_TELA_CHEIA=1`, testa em tela cheia exclusiva.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

#[test]
#[ignore = "abre uma janela por alguns segundos"]
fn panel_appears_and_leaves() {
    let exe = std::env::current_exe().unwrap();
    let debug: PathBuf = exe
        .ancestors()
        .find(|folder| folder.join("coolhead_ingame.dll").is_file())
        .expect("compile a DLL antes")
        .into();
    let fullscreen = std::env::var_os("COOLHEAD_TELA_CHEIA").is_some();
    let mut game = Command::new(debug.join(r"examples\alvo.exe"));
    game.arg("9").stdout(Stdio::piped());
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
    for second in 0..4 {
        panel.set_text(&format!("FPS 60\nCPU 50 °C\nteste {second}"));
        std::thread::sleep(Duration::from_secs(1));
    }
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
