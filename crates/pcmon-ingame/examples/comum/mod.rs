//! O que os "jogos" de teste têm em comum: uma cor só na tela, e contam os pixels que alguém
//! desenhou por cima.
//!
//! `alvo SEGUNDOS [--tela-cheia | --na-frente] [--redimensionar] [--recriar] [--cair]`. Com
//! `COOLHEAD_PRINT=arquivo.bmp`, salva a tela com o painel. Com `COOLHEAD_LIVRE=1`, passa de 100
//! FPS: espera 4 ms entre os quadros, e não o monitor. A cada segundo escreve quantos quadros fez,
//! para conferir quem mede de fora. Sem placa de vídeo, o desenho é pelo processador.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub type Size = (u32, u32);

/// Um céu claro, o caso mais difícil para ler letras brancas.
pub const SKY: [u8; 3] = [0xA1, 0xB1, 0xBA];
const FULL: Size = (1920, 1080);
const SMALL: Size = (1280, 720);
/// Tempo para o painel já estar na tela quando algo muda.
const CHANGES_AT: Duration = Duration::from_secs(4);
const RESIZE_EVERY: Duration = Duration::from_millis(700);
const RESIZES: u32 = 4;

/// Imagem lida da tela, em RGBA.
pub struct Image {
    pub size: Size,
    pub pixels: Vec<u8>,
}

pub trait Game: Sized {
    fn new(window: HWND, size: Size) -> Result<Self>;
    fn resize(&mut self, size: Size) -> Result<()>;
    /// `Ok(false)`: o Windows não deixou.
    fn fullscreen(&mut self, _on: bool) -> Result<bool> {
        Ok(false)
    }
    /// Pinta tudo de [`SKY`] e mostra. Com `read`, devolve antes o que ficou na mesma imagem da
    /// última vez, já com o que desenharam por cima.
    fn frame(&mut self, read: bool, vsync: bool) -> Result<Option<Image>>;
    /// Perde a placa, como quando o driver trava ou é atualizado.
    fn lose(&mut self) {}
}

#[link(name = "gdi32")]
unsafe extern "system" {
    /// 1 quando um programa é dono da tela de verdade, sem o Windows compor a imagem no meio.
    fn D3DKMTCheckExclusiveOwnership() -> u8;
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: repassa exatamente o que o Windows mandou.
    unsafe { DefWindowProcW(window, message, a, b) }
}

pub fn run<G: Game>() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let has = |name: &str| args.iter().any(|arg| arg == name);
    let seconds = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    let fullscreen = has("--tela-cheia");
    let front = fullscreen || has("--na-frente");
    let (resizing, mut recreate, crash) = (has("--redimensionar"), has("--recriar"), has("--cair"));
    let window = open_window(front)?;
    let mut game = G::new(window, FULL)?;
    if front {
        // SAFETY: a janela é nossa.
        let _ = unsafe { SetForegroundWindow(window) };
    }
    let mut exclusive_mode = false;
    if fullscreen {
        // O Windows só aceita com a janela na frente: espera até 5 s por isso.
        let start = Instant::now();
        while !exclusive_mode && start.elapsed() < Duration::from_secs(5) {
            exclusive_mode = game.fullscreen(true)?;
            pump();
            std::thread::sleep(Duration::from_millis(100));
        }
        if exclusive_mode {
            game.resize(client_size(window)?)?;
        } else {
            eprintln!("sem tela cheia exclusiva: fica sem borda");
        }
    }

    let start = Instant::now();
    let mut next = Duration::ZERO;
    let mut resizes = 0;
    let (mut frames, mut counted) = (0u32, start);
    let free = std::env::var_os("COOLHEAD_LIVRE").is_some();
    while start.elapsed() < Duration::from_secs(seconds) {
        pump();
        let elapsed = start.elapsed();
        if crash && elapsed >= CHANGES_AT {
            std::process::abort();
        }
        if resizing && resizes < RESIZES && elapsed >= CHANGES_AT + RESIZE_EVERY * resizes {
            resizes += 1;
            let size = if resizes % 2 == 1 { SMALL } else { FULL };
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            // SAFETY: a janela é nossa.
            unsafe { SetWindowPos(window, None, 0, 0, size.0 as i32, size.1 as i32, flags)? };
            game.resize(size)?;
        }
        if recreate && elapsed >= CHANGES_AT {
            recreate = false;
            game.lose();
            let after = game.frame(false, false);
            eprintln!("depois de perder a placa: {:?}", after.map(|_| ()));
            drop(game);
            game = G::new(window, FULL)?;
        }
        let image = game.frame(elapsed >= next, !free)?;
        frames += 1;
        if free {
            std::thread::sleep(Duration::from_millis(4));
        }
        if let Some(image) = image {
            next += Duration::from_secs(1);
            // `GetFullscreenState` diz sim até quando o Windows troca por "tela cheia otimizada".
            // SAFETY: sem parâmetros.
            let exclusive = unsafe { D3DKMTCheckExclusiveOwnership() } == 1;
            let changed = changed_pixels(&image);
            let fps = f64::from(frames) / counted.elapsed().as_secs_f64();
            (frames, counted) = (0, Instant::now());
            println!("pixels={changed} exclusiva={exclusive} fps={fps:.1}");
        }
    }
    if exclusive_mode {
        game.fullscreen(false)?;
    }
    Ok(())
}

fn open_window(front: bool) -> Result<HWND> {
    // Sem opção nenhuma, a janela fica fora do monitor: não atrapalha quem está usando o PC.
    let (style, x, show) = if front {
        (WS_EX_TOPMOST, 0, SW_SHOW)
    } else {
        (
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            -10_000,
            SW_SHOWNOACTIVATE,
        )
    };
    // SAFETY: uso comum de janela; os textos são fixos.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("CoolheadAlvo"),
            ..Default::default()
        });
        let window = CreateWindowExW(
            style,
            w!("CoolheadAlvo"),
            w!("Coolhead: teste do painel"),
            WS_POPUP,
            x,
            0,
            FULL.0 as i32,
            FULL.1 as i32,
            None,
            None,
            Some(instance),
            None,
        )?;
        let _ = ShowWindow(window, show);
        Ok(window)
    }
}

fn client_size(window: HWND) -> Result<Size> {
    let mut rect = Default::default();
    // SAFETY: `rect` vive durante a chamada.
    unsafe { GetClientRect(window, &mut rect)? };
    Ok((rect.right as u32, rect.bottom as u32))
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: `message` vive durante as chamadas.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

fn changed_pixels(image: &Image) -> usize {
    let same = |pixel: &[u8; 4]| pixel.iter().zip(SKY).all(|(a, b)| a.abs_diff(b) <= 1);
    let pixels = image.pixels.as_chunks::<4>().0;
    let changed = pixels.iter().filter(|pixel| !same(pixel)).count();
    if changed > 500
        && let Some(file) = std::env::var_os("COOLHEAD_PRINT")
    {
        std::fs::write(file, bitmap(image)).expect("salvar o print");
    }
    changed
}

/// BMP de 32 bits, com a primeira linha em cima.
fn bitmap(image: &Image) -> Vec<u8> {
    let mut file = b"BM".to_vec();
    let height = -(image.size.1 as i32);
    let length = image.pixels.len() as u32;
    for value in [54 + length, 0, 54, 40, image.size.0, height as u32] {
        file.extend(value.to_le_bytes());
    }
    file.extend([1, 0, 32, 0]);
    file.extend([0; 24]);
    let pixels = image.pixels.as_chunks::<4>().0;
    file.extend(pixels.iter().flat_map(|p| [p[2], p[1], p[0], 255]));
    file
}
