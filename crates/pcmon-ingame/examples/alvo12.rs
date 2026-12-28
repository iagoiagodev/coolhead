//! "Jogo" de teste em DirectX 12. As opções estão em `comum`.

mod comum;

use std::mem::ManuallyDrop;

use comum::{Game, Image, Result, SKY, Size};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

const BUFFERS: u32 = 3;

struct Dx12 {
    chain: IDXGISwapChain3,
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    heap: ID3D12DescriptorHeap,
    fence: ID3D12Fence,
    sent: u64,
    shown: [bool; BUFFERS as usize],
}

fn main() -> Result<()> {
    comum::run::<Dx12>()
}

impl Game for Dx12 {
    fn new(window: HWND, size: Size) -> Result<Self> {
        // SAFETY: uso comum; as descrições vivem durante cada chamada.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let mut device: Option<ID3D12Device> = None;
            if D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device).is_err() {
                let warp: IDXGIAdapter = factory.EnumWarpAdapter()?;
                D3D12CreateDevice(&warp, D3D_FEATURE_LEVEL_11_0, &mut device)?;
            }
            let device = device.unwrap();
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())?;
            let chain = factory.CreateSwapChainForHwnd(
                &queue,
                window,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.0,
                    Height: size.1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: BUFFERS,
                    // Guarda a imagem depois de mostrar, para poder contar os pixels.
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    ..Default::default()
                },
                None,
                None,
            )?;
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.Close()?;
            let heap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                ..Default::default()
            })?;
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            Ok(Self {
                chain: chain.cast()?,
                device,
                queue,
                allocator,
                list,
                heap,
                fence,
                sent: 0,
                shown: Default::default(),
            })
        }
    }

    fn resize(&mut self, size: Size) -> Result<()> {
        self.shown = Default::default();
        // SAFETY: cada quadro espera a placa acabar, e nada nosso segura as imagens entre eles.
        unsafe {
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
        // SAFETY: uso comum, tudo nesta thread, e a placa acaba antes de soltar cada peça.
        unsafe {
            let index = self.chain.GetCurrentBackBufferIndex();
            let buffer: ID3D12Resource = self.chain.GetBuffer(index)?;
            let image = match read && self.shown[index as usize] {
                true => Some(self.read(&buffer)?),
                false => None,
            };
            self.begin()?;
            self.turn(
                &buffer,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
            let view = self.heap.GetCPUDescriptorHandleForHeapStart();
            (self.device).CreateRenderTargetView(&buffer, None, view);
            let [red, green, blue] = SKY.map(|part| f32::from(part) / 255.0);
            (self.list).ClearRenderTargetView(view, &[red, green, blue, 1.0], None);
            self.turn(
                &buffer,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_PRESENT,
            );
            self.send()?;
            (self.chain)
                .Present(u32::from(vsync), DXGI_PRESENT(0))
                .ok()?;
            self.shown[index as usize] = true;
            // Quem desenha por cima usa a mesma fila: espera por ele também.
            self.wait()?;
            Ok(image)
        }
    }

    fn lose(&mut self) {
        if let Ok(device) = self.device.cast::<ID3D12Device5>() {
            // SAFETY: feita para testar isto mesmo.
            unsafe { device.RemoveDevice() };
        }
    }
}

impl Dx12 {
    unsafe fn begin(&self) -> Result<()> {
        // SAFETY: a placa já acabou o que foi mandado antes.
        unsafe {
            self.allocator.Reset()?;
            self.list.Reset(&self.allocator, None)?;
        }
        Ok(())
    }

    unsafe fn send(&mut self) -> Result<()> {
        // SAFETY: a lista foi fechada agora.
        unsafe {
            self.list.Close()?;
            self.queue.ExecuteCommandLists(&[Some(self.list.cast()?)]);
        }
        self.wait()
    }

    fn wait(&mut self) -> Result<()> {
        self.sent += 1;
        // SAFETY: sem evento, a chamada só volta quando a placa acaba.
        unsafe {
            self.queue.Signal(&self.fence, self.sent)?;
            (self.fence).SetEventOnCompletion(self.sent, HANDLE::default())?;
        }
        Ok(())
    }

    unsafe fn turn(
        &self,
        buffer: &ID3D12Resource,
        before: D3D12_RESOURCE_STATES,
        after: D3D12_RESOURCE_STATES,
    ) {
        let mut barrier = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            ..Default::default()
        };
        barrier.Anonymous.Transition = ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
            pResource: ManuallyDrop::new(Some(buffer.clone())),
            Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
            StateBefore: before,
            StateAfter: after,
        });
        // SAFETY: a lista está aberta. Depois da chamada, solta a cópia de `buffer`.
        unsafe {
            self.list.ResourceBarrier(std::slice::from_ref(&barrier));
            let mut transition = ManuallyDrop::into_inner(barrier.Anonymous.Transition);
            ManuallyDrop::drop(&mut transition.pResource);
        }
    }

    unsafe fn read(&mut self, buffer: &ID3D12Resource) -> Result<Image> {
        // SAFETY: a cópia tem o tamanho que a placa pediu, e as linhas lidas ficam dentro dela.
        unsafe {
            let desc = buffer.GetDesc();
            let mut place = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            let mut total = 0;
            (self.device).GetCopyableFootprints(
                &desc,
                0,
                1,
                0,
                Some(&mut place),
                None,
                None,
                Some(&mut total),
            );
            let mut copy: Option<ID3D12Resource> = None;
            self.device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_READBACK,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: total,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut copy,
            )?;
            let copy = copy.unwrap();
            self.begin()?;
            self.turn(
                buffer,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            );
            let mut to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(copy.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                ..Default::default()
            };
            to.Anonymous.PlacedFootprint = place;
            let mut from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(buffer.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                ..Default::default()
            };
            self.list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            ManuallyDrop::drop(&mut to.pResource);
            ManuallyDrop::drop(&mut from.pResource);
            self.turn(
                buffer,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_PRESENT,
            );
            self.send()?;
            let mut data = std::ptr::null_mut();
            copy.Map(0, None, Some(&mut data))?;
            let mut pixels = Vec::new();
            for y in 0..desc.Height as usize {
                let pitch = place.Footprint.RowPitch as usize;
                let row = data.cast::<u8>().add(y * pitch);
                pixels.extend(std::slice::from_raw_parts(row, desc.Width as usize * 4));
            }
            copy.Unmap(0, None);
            Ok(Image {
                size: (desc.Width as u32, desc.Height),
                pixels,
            })
        }
    }
}
