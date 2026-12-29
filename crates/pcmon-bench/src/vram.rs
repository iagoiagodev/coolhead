//! Memória da placa de vídeo: grava, lê de volta e conta os bits trocados. Não muda nenhum
//! ajuste da placa.
//!
//! Estudo para o clock da memória. A memória pode repetir uma leitura com erro e entregar o valor
//! certo, só que mais devagar: por isso a velocidade também conta.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use windows::Win32::Foundation::{HMODULE, S_FALSE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_TYPELESS;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, PCSTR, s};

use crate::gpu::{best_adapter, bytes, compile};

const MB: u64 = 1024 * 1024;
/// O DirectX 11 sempre aceita blocos deste tamanho.
const BLOCK: u32 = 128 * MB as u32;
/// Bytes de um grupo de `vram.hlsl`: 1024 x 16.
const GROUP: u32 = 16 * 1024;
/// Um jogo aberto ainda precisa de espaço.
const MOST: u64 = 4096 * MB;
/// Quanto a velocidade oscila de uma medida para outra sem nada mudar.
const NOISE: f64 = 0.02;
const WAIT_MAX: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VramCheck {
    pub tested_bytes: u64,
    pub passes: u32,
    pub wrong_bits: u64,
    /// A melhor volta.
    pub read_gb_s: f64,
}

impl VramCheck {
    /// Um passo a mais só fica se não errou nada e não ficou mais lento que o anterior.
    pub fn holds(&self, before: &VramCheck) -> bool {
        self.wrong_bits == 0 && self.read_gb_s >= before.read_gb_s * (1.0 - NOISE)
    }
}

/// Testa metade da memória livre da placa mais forte, ou da mais forte de um fabricante.
pub fn check_vram(vendor: Option<u32>, duration: Duration) -> Result<VramCheck> {
    let adapter: IDXGIAdapter = best_adapter(vendor)?.0.cast()?;
    let mut memory = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: a saída vive durante a chamada.
    unsafe {
        let adapter: IDXGIAdapter3 = adapter.cast()?;
        adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut memory)?;
    }
    let free = memory.Budget.saturating_sub(memory.CurrentUsage);
    let blocks = (free / 2).min(MOST) / u64::from(BLOCK);
    ensure!(blocks > 0, "pouca memória livre na placa de vídeo");
    Memory::new(
        Some(&adapter),
        D3D_DRIVER_TYPE_UNKNOWN,
        blocks as usize,
        BLOCK,
    )?
    .check(duration, false)
}

#[repr(C)]
struct Job {
    seed: u32,
    flip: u32,
    fault: u32,
    unused: u32,
}

struct Memory {
    context: ID3D11DeviceContext,
    fill: ID3D11ComputeShader,
    check: ID3D11ComputeShader,
    job: ID3D11Buffer,
    blocks: Vec<ID3D11UnorderedAccessView>,
    block_bytes: u32,
    wrong: ID3D11Buffer,
    wrong_view: ID3D11UnorderedAccessView,
    /// Cópia que o processador consegue ler.
    answer: ID3D11Buffer,
    done: ID3D11Query,
}

impl Memory {
    fn new(
        adapter: Option<&IDXGIAdapter>,
        driver: D3D_DRIVER_TYPE,
        blocks: usize,
        block_bytes: u32,
    ) -> Result<Self> {
        // SAFETY: as descrições e os ponteiros de saída vivem durante cada chamada.
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                adapter,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_SINGLETHREADED,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .context("a placa de vídeo não aceita DirectX 11")?;
            let device = device.context("DirectX sem placa")?;
            let shader = |entry: PCSTR| -> Result<ID3D11ComputeShader> {
                let code = compile(include_str!("vram.hlsl"), entry, s!("cs_5_0"))?;
                let mut shader = None;
                device.CreateComputeShader(bytes(&code), None, Some(&mut shader))?;
                shader.context("sombreador vazio")
            };
            let blocks = (0..blocks).map(|_| Ok(raw(&device, block_bytes)?.1));
            let (wrong, wrong_view) = raw(&device, 16)?;
            let mut done = None;
            let event = D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            };
            device.CreateQuery(&event, Some(&mut done))?;
            Ok(Self {
                context: context.context("DirectX sem placa")?,
                fill: shader(s!("fill"))?,
                check: shader(s!("check"))?,
                job: buffer(
                    &device,
                    16,
                    D3D11_USAGE_DEFAULT,
                    D3D11_BIND_CONSTANT_BUFFER.0,
                    0,
                    0,
                )?,
                blocks: blocks.collect::<Result<_>>()?,
                block_bytes,
                wrong,
                wrong_view,
                answer: buffer(
                    &device,
                    16,
                    D3D11_USAGE_STAGING,
                    0,
                    D3D11_CPU_ACCESS_READ.0,
                    0,
                )?,
                done: done.context("consulta não criada")?,
            })
        }
    }

    /// Sempre faz pelo menos uma volta inteira, com cada bit nos dois valores.
    fn check(&self, duration: Duration, fault: bool) -> Result<VramCheck> {
        let total = self.blocks.len() as u64 * u64::from(self.block_bytes);
        let mut result = VramCheck {
            tested_bytes: total,
            passes: 0,
            wrong_bits: 0,
            read_gb_s: 0.0,
        };
        let start = Instant::now();
        while result.passes < 2 || start.elapsed() < duration {
            let flip = if result.passes.is_multiple_of(2) {
                0
            } else {
                u32::MAX
            };
            // Cada bloco com o seu desenho: ler o endereço errado também aparece.
            let round = result.passes / 2 * 4096;
            let seed = |block: usize| (round + block as u32).wrapping_mul(0x9E37_79B1);
            // Tudo é gravado antes de conferir, para a leitura vir da memória e não do cache.
            self.run(&self.fill, seed, flip, fault)?;
            // SAFETY: a vista vive durante a chamada.
            unsafe {
                let zero = [0; 4];
                self.context
                    .ClearUnorderedAccessViewUint(&self.wrong_view, &zero);
            }
            let reading = Instant::now();
            self.run(&self.check, seed, flip, false)?;
            let speed = total as f64 / 1e9 / reading.elapsed().as_secs_f64();
            result.read_gb_s = result.read_gb_s.max(speed);
            result.wrong_bits += u64::from(self.wrong()?);
            result.passes += 1;
        }
        Ok(result)
    }

    fn run(
        &self,
        shader: &ID3D11ComputeShader,
        seed: impl Fn(usize) -> u32,
        flip: u32,
        fault: bool,
    ) -> Result<()> {
        // SAFETY: os recursos são do mesmo dispositivo e vivem durante as chamadas.
        unsafe {
            let context = &self.context;
            context.CSSetShader(shader, None);
            context.CSSetConstantBuffers(0, Some(&[Some(self.job.clone())]));
            for (index, block) in self.blocks.iter().enumerate() {
                let job = Job {
                    seed: seed(index),
                    flip,
                    fault: fault.into(),
                    unused: 0,
                };
                context.UpdateSubresource(&self.job, 0, None, (&raw const job).cast(), 0, 0);
                let views = [Some(block.clone()), Some(self.wrong_view.clone())];
                context.CSSetUnorderedAccessViews(0, 2, Some(views.as_ptr()), None);
                context.Dispatch(self.block_bytes / GROUP, 1, 1);
                // Um bloco por envio: a placa responde ao Windows entre um e outro.
                context.Flush();
            }
            context.End(&self.done);
        }
        self.wait()
    }

    fn wait(&self) -> Result<()> {
        let start = Instant::now();
        loop {
            // SAFETY: sem dados de saída, só o estado da consulta.
            let state = unsafe {
                (Interface::vtable(&self.context).GetData)(
                    self.context.as_raw(),
                    self.done.as_raw(),
                    std::ptr::null_mut(),
                    0,
                    0,
                )
            };
            state.ok().context("a placa parou de responder")?;
            if state != S_FALSE {
                return Ok(());
            }
            ensure!(start.elapsed() < WAIT_MAX, "a placa demorou demais");
            std::thread::yield_now();
        }
    }

    fn wrong(&self) -> Result<u32> {
        // SAFETY: a cópia tem 16 bytes e só é lida enquanto está mapeada.
        unsafe {
            self.context.CopyResource(&self.answer, &self.wrong);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&self.answer, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .context("a placa parou de responder")?;
            let wrong = map.pData.cast::<u32>().read();
            self.context.Unmap(&self.answer, 0);
            Ok(wrong)
        }
    }
}

fn buffer(
    device: &ID3D11Device,
    size: u32,
    usage: D3D11_USAGE,
    bind: i32,
    access: i32,
    misc: i32,
) -> Result<ID3D11Buffer> {
    let about = D3D11_BUFFER_DESC {
        ByteWidth: size,
        Usage: usage,
        BindFlags: bind as u32,
        CPUAccessFlags: access as u32,
        MiscFlags: misc as u32,
        StructureByteStride: 0,
    };
    let mut buffer = None;
    // SAFETY: a descrição e a saída vivem durante a chamada.
    unsafe { device.CreateBuffer(&about, None, Some(&mut buffer)) }
        .context("a placa não tem memória livre")?;
    buffer.context("memória não reservada")
}

fn raw(device: &ID3D11Device, size: u32) -> Result<(ID3D11Buffer, ID3D11UnorderedAccessView)> {
    let buffer = buffer(
        device,
        size,
        D3D11_USAGE_DEFAULT,
        D3D11_BIND_UNORDERED_ACCESS.0,
        0,
        D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0,
    )?;
    let about = D3D11_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R32_TYPELESS,
        ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
        Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D11_BUFFER_UAV {
                FirstElement: 0,
                NumElements: size / 4,
                Flags: D3D11_BUFFER_UAV_FLAG_RAW.0 as u32,
            },
        },
    };
    let mut view = None;
    // SAFETY: a descrição e a saída vivem durante a chamada.
    unsafe { device.CreateUnorderedAccessView(&buffer, Some(&about), Some(&mut view)) }?;
    Ok((buffer, view.context("vista não criada")?))
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;

    use super::*;

    /// Pelo desenho por software do Windows: não usa a placa.
    #[test]
    fn a_single_wrong_bit_is_found() {
        let memory = Memory::new(None, D3D_DRIVER_TYPE_WARP, 2, 4 * MB as u32).unwrap();
        let good = memory.check(Duration::ZERO, false).unwrap();
        assert_eq!((good.passes, good.wrong_bits), (2, 0));
        assert_eq!(good.tested_bytes, 8 * MB);
        assert!(good.read_gb_s > 0.0);
        // Um bit em cada um dos 2 blocos, nas 2 voltas.
        assert_eq!(memory.check(Duration::ZERO, true).unwrap().wrong_bits, 4);
        assert_eq!(memory.check(Duration::ZERO, false).unwrap().wrong_bits, 0);
    }

    #[test]
    fn a_step_that_errs_or_slows_down_goes_back() {
        let at = |wrong_bits, read_gb_s| VramCheck {
            tested_bytes: 1,
            passes: 2,
            wrong_bits,
            read_gb_s,
        };
        let before = at(0, 250.0);
        assert!(at(0, 255.0).holds(&before));
        assert!(at(0, 248.0).holds(&before));
        // Sem erro à vista, mas repetindo leituras.
        assert!(!at(0, 240.0).holds(&before));
        assert!(!at(1, 260.0).holds(&before));
    }
}
