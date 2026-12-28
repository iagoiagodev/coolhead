//! Desenho do imgui com o dispositivo do jogo. O estado dele é guardado e devolvido inteiro a cada
//! quadro, e nenhuma imagem da tela fica presa entre um quadro e outro.

use std::ffi::c_void;
use std::mem::offset_of;

use hudhook::RenderContext;
use hudhook::imgui::{DrawCmd, DrawData, DrawIdx, DrawVert, TextureId};
use hudhook::windows::Win32::Foundation::{E_FAIL, RECT};
use hudhook::windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use hudhook::windows::Win32::Graphics::Direct3D::{
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob, ID3DInclude,
};
use hudhook::windows::Win32::Graphics::Direct3D11::*;
use hudhook::windows::Win32::Graphics::Dxgi::Common::*;
use hudhook::windows::Win32::Graphics::Dxgi::IDXGISwapChain;
use hudhook::windows::core::{Error, Interface, PCSTR, Result, s};

const SHADER: &str = include_str!("overlay.hlsl");
/// Uma imagem por tamanho de letra; bem mais do que o overlay usa.
const MAX_TEXTURES: usize = 64;

#[repr(C)]
struct Constants {
    scale: [f32; 2],
    linear: f32,
    _padding: f32,
}

#[derive(Default)]
struct Buffer {
    handle: Option<ID3D11Buffer>,
    size: usize,
}

struct Texture {
    image: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
    size: (u32, u32),
}

pub struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext1,
    /// O nosso estado; o do jogo sai enquanto desenhamos e volta depois.
    state: ID3DDeviceContextState,
    layout: Option<ID3D11InputLayout>,
    vertex_shader: Option<ID3D11VertexShader>,
    pixel_shader: Option<ID3D11PixelShader>,
    blend: Option<ID3D11BlendState>,
    rasterizer: Option<ID3D11RasterizerState>,
    depth: Option<ID3D11DepthStencilState>,
    sampler: Option<ID3D11SamplerState>,
    constants: Buffer,
    vertices: Buffer,
    indices: Buffer,
    textures: Vec<Texture>,
}

impl Gpu {
    pub fn new(device: ID3D11Device) -> Result<Self> {
        let (vertex_code, pixel_code) = (
            compile(s!("point_main"), s!("vs_4_0"))?,
            compile(s!("paint_main"), s!("ps_4_0"))?,
        );
        let element = |name, format, offset| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            Format: format,
            AlignedByteOffset: offset as u32,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            ..Default::default()
        };
        let elements = [
            element(
                s!("POSITION"),
                DXGI_FORMAT_R32G32_FLOAT,
                offset_of!(DrawVert, pos),
            ),
            element(
                s!("TEXCOORD"),
                DXGI_FORMAT_R32G32_FLOAT,
                offset_of!(DrawVert, uv),
            ),
            element(
                s!("COLOR"),
                DXGI_FORMAT_R8G8B8A8_UNORM,
                offset_of!(DrawVert, col),
            ),
        ];
        let mut blend = D3D11_BLEND_DESC::default();
        blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_SRC_ALPHA,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        // SAFETY: uso comum; as descrições e os ponteiros vivem durante cada chamada.
        unsafe {
            let device1: ID3D11Device1 = device.cast()?;
            let single = device.GetCreationFlags() & D3D11_CREATE_DEVICE_SINGLETHREADED.0;
            let flags = match single {
                0 => 0,
                _ => D3D11_1_CREATE_DEVICE_CONTEXT_STATE_SINGLETHREADED.0 as u32,
            };
            let state = made(|out| {
                device1.CreateDeviceContextState(
                    flags,
                    &[device.GetFeatureLevel()],
                    D3D11_SDK_VERSION,
                    &ID3D11Device::IID,
                    None,
                    Some(out),
                )
            })?;
            let mut gpu = Self {
                context: device.GetImmediateContext()?.cast()?,
                state,
                layout: None,
                vertex_shader: None,
                pixel_shader: None,
                blend: None,
                rasterizer: None,
                depth: None,
                sampler: None,
                constants: Buffer::default(),
                vertices: Buffer::default(),
                indices: Buffer::default(),
                textures: Vec::new(),
                device,
            };
            let device = &gpu.device;
            device.CreateInputLayout(&elements, &vertex_code, Some(&mut gpu.layout))?;
            device.CreateVertexShader(&vertex_code, None, Some(&mut gpu.vertex_shader))?;
            device.CreatePixelShader(&pixel_code, None, Some(&mut gpu.pixel_shader))?;
            device.CreateBlendState(&blend, Some(&mut gpu.blend))?;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ScissorEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut gpu.rasterizer),
            )?;
            // Sem profundidade nem estêncil.
            device.CreateDepthStencilState(
                &D3D11_DEPTH_STENCIL_DESC {
                    DepthFunc: D3D11_COMPARISON_ALWAYS,
                    ..Default::default()
                },
                Some(&mut gpu.depth),
            )?;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_ALWAYS,
                    ..Default::default()
                },
                Some(&mut gpu.sampler),
            )?;
            Ok(gpu)
        }
    }

    pub fn is_from(&self, device: &ID3D11Device) -> bool {
        self.device.as_raw() == device.as_raw()
    }

    /// Desenha por cima da imagem que o jogo vai mostrar.
    ///
    /// # Safety
    /// Só de dentro de `Present`, com a tela que o jogo passou e deste mesmo dispositivo.
    pub unsafe fn draw(&mut self, data: &DrawData, chain: &IDXGISwapChain) -> Result<()> {
        if data.total_vtx_count <= 0 || data.total_idx_count <= 0 {
            return Ok(());
        }
        // SAFETY: a imagem é da tela viva; o contexto é o do jogo, parado nesta chamada.
        unsafe {
            let image: ID3D11Texture2D = chain.GetBuffer(0)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            image.GetDesc(&mut desc);
            let view = made(|out| self.device.CreateRenderTargetView(&image, None, Some(out)))?;
            let mut game = None;
            self.context
                .SwapDeviceContextState(&self.state, Some(&mut game));
            let drawn = self.draw_on(data, view, &desc);
            // Solta a imagem: presa aqui, o jogo não conseguiria mudar o tamanho da tela.
            self.context.ClearState();
            self.context.SwapDeviceContextState(game.as_ref(), None);
            drawn
        }
    }

    unsafe fn draw_on(
        &mut self,
        data: &DrawData,
        view: ID3D11RenderTargetView,
        desc: &D3D11_TEXTURE2D_DESC,
    ) -> Result<()> {
        let (width, height) = (desc.Width as f32, desc.Height as f32);
        let linear = [
            DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
            DXGI_FORMAT_R16G16B16A16_FLOAT,
        ];
        let constants = Constants {
            scale: [2.0 / width, 2.0 / height],
            linear: f32::from(linear.contains(&desc.Format)),
            _padding: 0.0,
        };
        let (device, context) = (&self.device, &self.context);
        let lists = || data.draw_lists();
        // SAFETY: cada fatia é do quadro atual, e cada peça deste dispositivo.
        unsafe {
            (self.constants).fill(
                device,
                context,
                D3D11_BIND_CONSTANT_BUFFER,
                [std::slice::from_ref(&constants)].into_iter(),
                1,
            )?;
            let vertices = lists().map(|list| list.vtx_buffer());
            (self.vertices).fill(
                device,
                context,
                D3D11_BIND_VERTEX_BUFFER,
                vertices,
                data.total_vtx_count as usize,
            )?;
            let indices = lists().map(|list| list.idx_buffer());
            (self.indices).fill(
                device,
                context,
                D3D11_BIND_INDEX_BUFFER,
                indices,
                data.total_idx_count as usize,
            )?;

            context.OMSetRenderTargets(Some(&[Some(view)]), None);
            context.OMSetBlendState(self.blend.as_ref(), None, u32::MAX);
            context.OMSetDepthStencilState(self.depth.as_ref(), 0);
            context.RSSetState(self.rasterizer.as_ref());
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: width,
                Height: height,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            context.IASetInputLayout(self.layout.as_ref());
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            let (stride, offset) = (size_of::<DrawVert>() as u32, 0);
            context.IASetVertexBuffers(
                0,
                1,
                Some(&self.vertices.handle),
                Some(&stride),
                Some(&offset),
            );
            let kind = match size_of::<DrawIdx>() {
                2 => DXGI_FORMAT_R16_UINT,
                _ => DXGI_FORMAT_R32_UINT,
            };
            context.IASetIndexBuffer(self.indices.handle.as_ref(), kind, 0);
            context.VSSetShader(self.vertex_shader.as_ref(), None);
            context.VSSetConstantBuffers(0, Some(std::slice::from_ref(&self.constants.handle)));
            context.PSSetShader(self.pixel_shader.as_ref(), None);
            context.PSSetSamplers(0, Some(std::slice::from_ref(&self.sampler)));

            let (mut first_vertex, mut first_index) = (0, 0);
            for list in lists() {
                for command in list.commands() {
                    let DrawCmd::Elements { count, cmd_params } = command else {
                        continue;
                    };
                    let [left, top, right, bottom] = cmd_params.clip_rect;
                    let area = RECT {
                        left: left.max(0.0) as i32,
                        top: top.max(0.0) as i32,
                        right: right.min(width) as i32,
                        bottom: bottom.min(height) as i32,
                    };
                    let Some(texture) = self.textures.get(cmd_params.texture_id.id()) else {
                        continue;
                    };
                    if area.right <= area.left || area.bottom <= area.top {
                        continue;
                    }
                    context.RSSetScissorRects(Some(&[area]));
                    context.PSSetShaderResources(0, Some(std::slice::from_ref(&texture.view)));
                    context.DrawIndexed(
                        count as u32,
                        (first_index + cmd_params.idx_offset) as u32,
                        (first_vertex + cmd_params.vtx_offset) as i32,
                    );
                }
                first_vertex += list.vtx_buffer().len();
                first_index += list.idx_buffer().len();
            }
        }
        Ok(())
    }

    fn upload(&self, texture: &Texture, data: &[u8]) -> Result<()> {
        let (width, height) = texture.size;
        if data.len() != width as usize * height as usize * 4 {
            return Err(E_FAIL.into());
        }
        // SAFETY: o tamanho foi conferido acima.
        unsafe {
            let pixels = data.as_ptr().cast();
            (self.context).UpdateSubresource(&texture.image, 0, None, pixels, width * 4, 0);
        }
        Ok(())
    }
}

impl RenderContext for Gpu {
    fn load_texture(&mut self, data: &[u8], width: u32, height: u32) -> Result<TextureId> {
        if self.textures.len() >= MAX_TEXTURES {
            return Err(E_FAIL.into());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        // SAFETY: `desc` vive durante as chamadas.
        let texture = unsafe {
            let image = made(|out| self.device.CreateTexture2D(&desc, None, Some(out)))?;
            let mut view = None;
            (self.device).CreateShaderResourceView(&image, None, Some(&mut view))?;
            Texture {
                image,
                view,
                size: (width, height),
            }
        };
        self.upload(&texture, data)?;
        self.textures.push(texture);
        Ok(TextureId::new(self.textures.len() - 1))
    }

    fn replace_texture(
        &mut self,
        id: TextureId,
        data: &[u8],
        width: u32,
        height: u32,
    ) -> Result<()> {
        let texture = self.textures.get(id.id());
        let texture = texture.filter(|texture| texture.size == (width, height));
        self.upload(texture.ok_or_else(|| Error::from(E_FAIL))?, data)
    }
}

impl Buffer {
    /// Troca o conteúdo, aumentando se não couber.
    ///
    /// # Safety
    /// `context` precisa ser o de `device`, só esta thread pode estar usando, e `parts` soma `total`.
    unsafe fn fill<'a, T: 'a>(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext1,
        kind: D3D11_BIND_FLAG,
        parts: impl Iterator<Item = &'a [T]>,
        total: usize,
    ) -> Result<()> {
        let needed = total * size_of::<T>();
        // SAFETY: o que é escrito cabe em `total`, conferido por quem chama.
        unsafe {
            if self.size < needed {
                self.size = 0;
                let size = needed.next_power_of_two();
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: size as u32,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: kind.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                };
                self.handle = Some(made(|out| device.CreateBuffer(&desc, None, Some(out)))?);
                self.size = size;
            }
            let handle = self.handle.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(handle, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            let mut next = mapped.pData.cast::<T>();
            for part in parts {
                next.copy_from_nonoverlapping(part.as_ptr(), part.len());
                next = next.add(part.len());
            }
            context.Unmap(handle, 0);
        }
        Ok(())
    }
}

/// Junta o jeito do Windows de devolver: um código e, à parte, a peça criada.
fn made<T>(create: impl FnOnce(&mut Option<T>) -> Result<()>) -> Result<T> {
    let mut out = None;
    create(&mut out)?;
    out.ok_or_else(|| E_FAIL.into())
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    // SAFETY: o texto é fixo, e o resultado é copiado antes de sair.
    unsafe {
        let code: ID3DBlob = {
            let mut out = None;
            D3DCompile(
                SHADER.as_ptr().cast::<c_void>(),
                SHADER.len(),
                None,
                None,
                None::<&ID3DInclude>,
                entry,
                target,
                0,
                0,
                &mut out,
                None,
            )?;
            out.ok_or_else(|| Error::from(E_FAIL))?
        };
        let bytes = code.GetBufferPointer().cast::<u8>();
        Ok(std::slice::from_raw_parts(bytes, code.GetBufferSize()).to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hudhook::windows::Win32::Foundation::HMODULE;
    use hudhook::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;

    /// Pelo processador, sem janela: confere o programa da placa e todas as peças.
    #[test]
    fn builds_everything() {
        let device = made(|out| {
            // SAFETY: uso comum; os ponteiros vivem durante a chamada.
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_FLAG(0),
                    None,
                    D3D11_SDK_VERSION,
                    Some(out),
                    None,
                    None,
                )
            }
        });
        let device = device.unwrap();
        let mut gpu = Gpu::new(device.clone()).unwrap();
        assert!(gpu.is_from(&device));
        let id = gpu.load_texture(&[255; 16], 2, 2).unwrap();
        gpu.replace_texture(id, &[0; 16], 2, 2).unwrap();
        assert!(gpu.replace_texture(id, &[0; 4], 1, 1).is_err());
        assert!(gpu.load_texture(&[0; 4], 2, 2).is_err());
    }
}
