//! "Jogo" de teste: uma cor só na tela, e conta os pixels que alguém desenhou por cima.
//!
//! `alvo SEGUNDOS [--tela-cheia | --na-frente]`. Com `COOLHEAD_PRINT=arquivo.bmp`, salva a tela com o painel.
//! Com `COOLHEAD_LIVRE=1`, passa de 100 FPS: espera 4 ms entre os quadros, e não o monitor.
//! A cada segundo escreve quantos quadros fez, para conferir quem mede de fora. Sem placa de vídeo,
//! o Windows desenha pelo processador.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

/// Um céu claro, o caso mais difícil para ler letras brancas.
const SKY: [u8; 3] = [0xA1, 0xB1, 0xBA];

#[link(name = "gdi32")]
unsafe extern "system" {
    /// 1 quando um programa é dono da tela de verdade, sem o Windows compor a imagem no meio.
    fn D3DKMTCheckExclusiveOwnership() -> u8;
}
unsafe extern "system" fn window_proc(window: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: repassa exatamente o que o Windows mandou.
    unsafe { DefWindowProcW(window, message, a, b) }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let seconds = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    let fullscreen = args.iter().any(|arg| arg == "--tela-cheia");
    let front = args.iter().any(|arg| arg == "--na-frente");
    // SAFETY: uso comum de janela e DirectX 11, tudo nesta thread e vivo até o fim da função.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("CoolheadAlvo"),
            ..Default::default()
        });
        // Sem opção nenhuma, a janela fica fora do monitor: não atrapalha quem está usando o PC.
        let window = CreateWindowExW(
            if fullscreen || front {
                WS_EX_TOPMOST
            } else {
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
            },
            w!("CoolheadAlvo"),
            w!("Coolhead: teste do painel"),
            WS_POPUP,
            if fullscreen || front { 0 } else { -10_000 },
            0,
            1920,
            1080,
            None,
            None,
            Some(instance),
            None,
        )?;
        let _ = ShowWindow(
            window,
            if fullscreen || front {
                SW_SHOW
            } else {
                SW_SHOWNOACTIVATE
            },
        );

        let (mut chain, mut device, mut context) = (None, None, None);
        let mut create = |kind| {
            D3D11CreateDeviceAndSwapChain(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                None,
                D3D11_SDK_VERSION,
                Some(&DXGI_SWAP_CHAIN_DESC {
                    BufferDesc: DXGI_MODE_DESC {
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        ..Default::default()
                    },
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 1,
                    OutputWindow: window,
                    Windowed: true.into(),
                    // Guarda a imagem depois de mostrar, para poder contar os pixels.
                    SwapEffect: DXGI_SWAP_EFFECT_SEQUENTIAL,
                    ..Default::default()
                }),
                Some(&mut chain),
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))?;
        let (chain, device, context) = (chain.unwrap(), device.unwrap(), context.unwrap());
        if front {
            let _ = SetForegroundWindow(window);
        }
        if fullscreen {
            // O Windows só aceita com a janela na frente: espera até 20 s por isso.
            let _ = SetForegroundWindow(window);
            let start = Instant::now();
            while let Err(error) = chain.SetFullscreenState(true, None) {
                if start.elapsed() > Duration::from_secs(20) {
                    return Err(error);
                }
                pump();
                std::thread::sleep(Duration::from_millis(100));
            }
            chain.ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }

        let start = Instant::now();
        let mut next = Duration::ZERO;
        let (mut frames, mut counted) = (0u32, start);
        let free = std::env::var_os("COOLHEAD_LIVRE").is_some();
        while start.elapsed() < Duration::from_secs(seconds) {
            pump();
            let buffer: ID3D11Texture2D = chain.GetBuffer(0)?;
            let mut view = None;
            device.CreateRenderTargetView(&buffer, None, Some(&mut view))?;
            let view = view.unwrap();
            let [red, green, blue] = SKY.map(|part| f32::from(part) / 255.0);
            context.ClearRenderTargetView(&view, &[red, green, blue, 1.0]);
            chain.Present(u32::from(!free), DXGI_PRESENT(0)).ok()?;
            frames += 1;
            if free {
                std::thread::sleep(Duration::from_millis(4));
            }
            if start.elapsed() >= next {
                next += Duration::from_secs(1);
                // `GetFullscreenState` diz sim até quando o Windows troca por "tela cheia otimizada".
                let exclusive = D3DKMTCheckExclusiveOwnership() == 1;
                let changed = changed_pixels(&device, &context, &buffer)?;
                let fps = f64::from(frames) / counted.elapsed().as_secs_f64();
                (frames, counted) = (0, Instant::now());
                println!("pixels={changed} exclusiva={exclusive} fps={fps:.1}");
            }
        }
        if fullscreen {
            chain.SetFullscreenState(false, None)?;
        }
    }
    Ok(())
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

unsafe fn changed_pixels(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    buffer: &ID3D11Texture2D,
) -> Result<usize> {
    // SAFETY: a cópia tem o mesmo formato da tela, e as linhas lidas ficam dentro dela.
    unsafe {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        buffer.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut copy = None;
        device.CreateTexture2D(&desc, None, Some(&mut copy))?;
        let copy = copy.unwrap();
        context.CopyResource(&copy, buffer);
        let mut data = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut data))?;
        let mut changed = 0;
        let print = std::env::var_os("COOLHEAD_PRINT");
        let mut image = Vec::new();
        for y in 0..desc.Height as usize {
            let row = data.pData.cast::<u8>().add(y * data.RowPitch as usize);
            let row = std::slice::from_raw_parts(row, desc.Width as usize * 4);
            changed += row
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[..3] != SKY)
                .count();
            if print.is_some() {
                image.extend(
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|p| [p[2], p[1], p[0], 255]),
                );
            }
        }
        context.Unmap(&copy, 0);
        if changed > 500
            && let Some(file) = print
        {
            std::fs::write(file, bitmap(desc.Width, desc.Height, &image)).expect("salvar o print");
        }
        Ok(changed)
    }
}

/// BMP de 32 bits, com a primeira linha em cima.
fn bitmap(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut file = b"BM".to_vec();
    let height = -(height as i32);
    for value in [54 + pixels.len() as u32, 0, 54, 40, width, height as u32] {
        file.extend(value.to_le_bytes());
    }
    file.extend([1, 0, 32, 0]);
    file.extend([0; 24]);
    file.extend(pixels);
    file
}
