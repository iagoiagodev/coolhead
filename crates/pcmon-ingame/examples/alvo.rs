//! "Jogo" de teste em DirectX 11. As opções estão em `comum`.

mod comum;

use comum::{Game, Image, Result, SKY, Size};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

struct Dx11 {
    chain: IDXGISwapChain,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    shown: bool,
}

fn main() -> Result<()> {
    comum::run::<Dx11>()
}

impl Game for Dx11 {
    fn new(window: HWND, size: Size) -> Result<Self> {
        let (mut chain, mut device, mut context) = (None, None, None);
        let mut create = |kind| {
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
                            Width: size.0,
                            Height: size.1,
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
            }
        };
        create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))?;
        Ok(Self {
            chain: chain.unwrap(),
            device: device.unwrap(),
            context: context.unwrap(),
            shown: false,
        })
    }

    fn resize(&mut self, size: Size) -> Result<()> {
        self.shown = false;
        // SAFETY: nada nosso segura as imagens entre os quadros.
        unsafe {
            self.context.ClearState();
            let flags = DXGI_SWAP_CHAIN_FLAG(0);
            (self.chain).ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, flags)?;
        }
        Ok(())
    }

    fn fullscreen(&mut self, on: bool) -> Result<bool> {
        // SAFETY: a tela é nossa.
        Ok(unsafe { self.chain.SetFullscreenState(on, None) }.is_ok())
    }

    fn frame(&mut self, read: bool, vsync: bool) -> Result<Option<Image>> {
        // SAFETY: uso comum, tudo nesta thread.
        unsafe {
            let buffer: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            let image = match read && self.shown {
                true => Some(self.read(&buffer)?),
                false => None,
            };
            let mut view = None;
            (self.device).CreateRenderTargetView(&buffer, None, Some(&mut view))?;
            let [red, green, blue] = SKY.map(|part| f32::from(part) / 255.0);
            (self.context).ClearRenderTargetView(&view.unwrap(), &[red, green, blue, 1.0]);
            (self.chain)
                .Present(u32::from(vsync), DXGI_PRESENT(0))
                .ok()?;
            self.shown = true;
            Ok(image)
        }
    }
}

impl Dx11 {
    unsafe fn read(&self, buffer: &ID3D11Texture2D) -> Result<Image> {
        // SAFETY: a cópia tem o mesmo formato da tela, e as linhas lidas ficam dentro dela.
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            buffer.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut copy = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut copy))?;
            let copy = copy.unwrap();
            self.context.CopyResource(&copy, buffer);
            let mut data = D3D11_MAPPED_SUBRESOURCE::default();
            (self.context).Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut data))?;
            let mut pixels = Vec::new();
            for y in 0..desc.Height as usize {
                let row = data.pData.cast::<u8>().add(y * data.RowPitch as usize);
                pixels.extend(std::slice::from_raw_parts(row, desc.Width as usize * 4));
            }
            self.context.Unmap(&copy, 0);
            Ok(Image {
                size: (desc.Width, desc.Height),
                pixels,
            })
        }
    }
}
