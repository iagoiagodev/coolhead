//! "Jogo" de teste: uma cor só na tela, e conta os pixels que alguém desenhou por cima.
//!
//! `alvo SEGUNDOS [--tela-cheia]`

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Result, w};

const COLOR: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

unsafe extern "system" fn window_proc(window: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: repassa exatamente o que o Windows mandou.
    unsafe { DefWindowProcW(window, message, a, b) }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let seconds = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    let fullscreen = args.iter().any(|arg| arg == "--tela-cheia");
    // SAFETY: uso comum de janela e DirectX 11, tudo nesta thread e vivo até o fim da função.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("CoolheadAlvo"),
            ..Default::default()
        });
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("CoolheadAlvo"),
            w!("Coolhead: teste do painel"),
            WS_OVERLAPPEDWINDOW,
            40,
            40,
            660,
            520,
            None,
            None,
            Some(instance),
            None,
        )?;
        // Em janela, não rouba o foco de quem está usando o PC.
        let _ = ShowWindow(
            window,
            if fullscreen {
                SW_SHOW
            } else {
                SW_SHOWNOACTIVATE
            },
        );

        let (mut chain, mut device, mut context) = (None, None, None);
        D3D11CreateDeviceAndSwapChain(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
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
        )?;
        let (chain, device, context) = (chain.unwrap(), device.unwrap(), context.unwrap());
        if fullscreen {
            chain.SetFullscreenState(true, None)?;
            chain.ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }

        let start = Instant::now();
        let mut next = Duration::ZERO;
        while start.elapsed() < Duration::from_secs(seconds) {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            let buffer: ID3D11Texture2D = chain.GetBuffer(0)?;
            let mut view = None;
            device.CreateRenderTargetView(&buffer, None, Some(&mut view))?;
            let view = view.unwrap();
            context.ClearRenderTargetView(&view, &COLOR);
            chain.Present(1, DXGI_PRESENT(0)).ok()?;
            if start.elapsed() >= next {
                next += Duration::from_millis(250);
                let mut exclusive = BOOL(0);
                chain.GetFullscreenState(Some(&mut exclusive), None)?;
                let changed = changed_pixels(&device, &context, &buffer)?;
                println!("pixels={changed} exclusiva={}", exclusive.as_bool());
            }
        }
        if fullscreen {
            chain.SetFullscreenState(false, None)?;
        }
    }
    Ok(())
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
        for y in 0..desc.Height as usize {
            let row = data.pData.cast::<u8>().add(y * data.RowPitch as usize);
            let row = std::slice::from_raw_parts(row, desc.Width as usize * 4);
            changed += row
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[..3] != [0, 0, 255])
                .count();
        }
        context.Unmap(&copy, 0);
        Ok(changed)
    }
}
