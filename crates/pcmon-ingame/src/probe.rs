//! Descobre com o que o jogo desenha, olhando quem mostra os quadros. Os arquivos carregados não
//! bastam: muito jogo carrega o DirectX 11 e o 12 e usa um só.

use std::sync::atomic::{AtomicBool, Ordering};

use hudhook::hooks::DummyHwnd;
use hudhook::windows::Win32::Foundation::HMODULE;
use hudhook::windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use hudhook::windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_FLAG, D3D11_SDK_VERSION, D3D11CreateDeviceAndSwapChain, ID3D11Device,
};
use hudhook::windows::Win32::Graphics::Direct3D12::ID3D12Device;
use hudhook::windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_MODE_DESC, DXGI_SAMPLE_DESC,
};
use hudhook::windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT_TEST, DXGI_SWAP_CHAIN_DESC, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGISwapChain,
    IDXGISwapChain1,
};
use hudhook::windows::core::{HRESULT, Interface};

use crate::hook::{self, Inside, Slot};

pub type Present = unsafe extern "system" fn(*mut std::ffi::c_void, u32, u32) -> HRESULT;
pub type Present1 =
    unsafe extern "system" fn(*mut std::ffi::c_void, u32, u32, *const std::ffi::c_void) -> HRESULT;

static PRESENT: Slot = Slot::new();
static PRESENT1: Slot = Slot::new();
static DX11: AtomicBool = AtomicBool::new(false);
static DX12: AtomicBool = AtomicBool::new(false);

/// Desvios que só olham. Saem antes de os de desenhar entrarem no mesmo lugar.
pub struct DxgiProbe;

impl DxgiProbe {
    pub fn start() -> Option<Self> {
        let (present, present1) = addresses()?;
        // SAFETY: os endereços vêm da tabela da própria DXGI, nas posições destas funções.
        let created = unsafe {
            PRESENT.create(present, on_present as *const ())
                | PRESENT1.create(present1, on_present1 as *const ())
        };
        let probe = Self;
        (created && hook::enable(&[&PRESENT, &PRESENT1])).then_some(probe)
    }

    pub fn saw_dx11(&self) -> bool {
        DX11.load(Ordering::Acquire)
    }

    pub fn saw_dx12(&self) -> bool {
        DX12.load(Ordering::Acquire)
    }
}

impl Drop for DxgiProbe {
    fn drop(&mut self) {
        hook::remove(&[&PRESENT, &PRESENT1]);
    }
}

unsafe extern "system" fn on_present(
    chain: *mut std::ffi::c_void,
    interval: u32,
    flags: u32,
) -> HRESULT {
    let _inside = Inside::enter();
    // SAFETY: repassa o que o jogo mandou; o desvio existe, porque esta função foi chamada.
    unsafe {
        look(chain, flags);
        PRESENT.original::<Present>()(chain, interval, flags)
    }
}

unsafe extern "system" fn on_present1(
    chain: *mut std::ffi::c_void,
    interval: u32,
    flags: u32,
    parameters: *const std::ffi::c_void,
) -> HRESULT {
    let _inside = Inside::enter();
    // SAFETY: idem.
    unsafe {
        look(chain, flags);
        PRESENT1.original::<Present1>()(chain, interval, flags, parameters)
    }
}

/// # Safety
/// `chain` precisa ser a `IDXGISwapChain` que o jogo está mostrando.
unsafe fn look(chain: *mut std::ffi::c_void, flags: u32) {
    if flags & DXGI_PRESENT_TEST.0 != 0 {
        return;
    }
    // SAFETY: garantido por quem chama; só empresta, sem mexer na contagem de donos.
    unsafe {
        let Some(chain) = IDXGISwapChain::from_raw_borrowed(&chain) else {
            return;
        };
        if chain.GetDevice::<ID3D12Device>().is_ok() {
            DX12.store(true, Ordering::Release);
        } else if chain.GetDevice::<ID3D11Device>().is_ok() {
            DX11.store(true, Ordering::Release);
        }
    }
}

/// `Present` e `Present1`, iguais para o DirectX 11 e o 12. Vêm de uma tela provisória.
pub fn addresses() -> Option<(usize, usize)> {
    let window = DummyHwnd::new();
    let create = |kind| {
        let mut chain = None;
        // SAFETY: uso comum; os ponteiros vivem durante a chamada.
        unsafe {
            D3D11CreateDeviceAndSwapChain(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                None,
                D3D11_SDK_VERSION,
                Some(&DXGI_SWAP_CHAIN_DESC {
                    BufferDesc: DXGI_MODE_DESC {
                        Width: 64,
                        Height: 64,
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        ..Default::default()
                    },
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 1,
                    OutputWindow: window.hwnd(),
                    Windowed: true.into(),
                    ..Default::default()
                }),
                Some(&mut chain),
                None,
                None,
                None,
            )
        }
        .ok()?;
        chain
    };
    let chain = create(D3D_DRIVER_TYPE_HARDWARE).or_else(|| create(D3D_DRIVER_TYPE_WARP))?;
    let chain: IDXGISwapChain1 = chain.cast().ok()?;
    let table = chain.vtable();
    Some((
        table.base__.Present as *const () as usize,
        table.Present1 as *const () as usize,
    ))
}
