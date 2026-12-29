//! Placa de vídeo: uma cena 3D nossa, desenhada numa imagem fora da tela. Assim a medida não
//! depende da janela, do monitor nem do V-Sync. O tempo vem do relógio da própria placa.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use pcmon_core::{Range, slowest_fps};
use windows::Win32::Foundation::{HMODULE, S_FALSE};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
    D3D_SRV_DIMENSION_TEXTURE2D, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, PCSTR, s};

use crate::Score;
use crate::probe::{CHART_POINTS, Phase, Probe, SLICES, Window, worst_slices};

const SCENE: &str = include_str!("scene.hlsl");
const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const SHADOW: u32 = 4096;
/// Iguais aos de `scene.hlsl`: 48 x 48 esferas, mais o chão.
const INSTANCES: u32 = 48 * 48 + 1;
const VERTICES: u32 = 48 * 24 * 6;
/// Quadros enviados antes de esperar o mais antigo, para a placa nunca ficar parada.
const AHEAD: usize = 3;
const LOW_MIN_FRAMES: usize = 100;
/// Pontos por quadro a cada segundo. Só escolhe o tamanho do número na tela.
const SCALE: f64 = 75.0;
const FAR: f32 = 120.0;
/// De quanto em quanto tempo o FPS da tela muda.
const SCREEN_MS: f64 = 500.0;

/// Devolve o resultado e o nome da placa testada.
pub fn run(probe: &Probe, duration: Duration) -> Result<(Score, String)> {
    probe.begin(Phase::Preparing);
    let (adapter, name) = best_adapter(None)?;
    let scene = Scene::new(&adapter)?;
    scene.play(probe, duration / 10, |_| ())?;
    probe.begin(Phase::Scene);
    let mut frames = Vec::new();
    let (mut total, mut slowest) = (0.0, 0.0_f64);
    let mut screen = Window::new(SCREEN_MS);
    let mut chart = Window::new(1000.0 * duration.as_secs_f64() / f64::from(CHART_POINTS));
    scene.play(probe, duration, |ms| {
        frames.push(ms);
        total += ms;
        slowest = slowest.max(ms);
        if let Some(now) = screen.add(ms) {
            let average = total / frames.len() as f64;
            probe.show_frames(
                now,
                Range {
                    average,
                    max: slowest,
                },
            );
        }
        if let Some(average) = chart.add(ms) {
            probe.add_chart(average);
        }
    })?;
    if frames.is_empty() {
        bail!("a placa de vídeo não terminou nenhum quadro");
    }
    probe.set_worst(worst_slices(&frames, SLICES));
    let average_fps = 1000.0 * frames.len() as f64 / total;
    let score = Score::Gpu {
        points: average_fps * SCALE,
        average_fps,
        low_1pct_fps: slowest_fps(frames, 100, LOW_MIN_FRAMES),
    };
    Ok((score, name))
}

pub fn name() -> Option<String> {
    best_adapter(None).ok().map(|(_, name)| name)
}

/// Momentos da cena que o teste de estabilidade desenha de novo e compara.
const SAME_FRAMES: [f32; 3] = [4.0, 11.0, 23.0];
/// Trabalho pesado entre uma comparação e outra.
const WORK: Duration = Duration::from_millis(700);

/// Teste de estabilidade: a placa trabalha pesado e, de tempo em tempo, desenha de novo as mesmas
/// imagens, que têm de sair iguais em todos os pontos. `Ok(false)`: saiu diferente. `Err`: a placa
/// parou de responder. `vendor` é o código do fabricante da placa que está sendo ajustada.
pub fn is_steady(vendor: u32, duration: Duration) -> Result<bool> {
    let (adapter, _) = best_adapter(Some(vendor))?;
    let scene = Scene::new(&adapter)?;
    let first = SAME_FRAMES.map(|seconds| scene.pixels(seconds));
    let first = first.into_iter().collect::<Result<Vec<_>>>()?;
    let (probe, start) = (Probe::default(), Instant::now());
    while start.elapsed() < duration {
        scene.play(&probe, WORK, |_| ())?;
        for (seconds, first) in SAME_FRAMES.into_iter().zip(&first) {
            if scene.pixels(seconds)? != *first {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// A placa mais forte do PC, ou a mais forte de um fabricante. O desenho por software do Windows
/// não conta.
pub fn best_adapter(vendor: Option<u32>) -> Result<(IDXGIAdapter1, String)> {
    // SAFETY: chamadas COM comuns, com ponteiros que a biblioteca controla.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory1()?;
        for index in 0.. {
            let Ok(adapter) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                index,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            ) else {
                break;
            };
            let about = adapter.GetDesc1()?;
            let wanted = vendor.is_none_or(|vendor| vendor == about.VendorId);
            if wanted && about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                let end = about.Description.iter().position(|c| *c == 0);
                let name = &about.Description[..end.unwrap_or(about.Description.len())];
                return Ok((adapter, String::from_utf16_lossy(name)));
            }
        }
    }
    bail!("nenhuma placa de vídeo encontrada")
}

#[repr(C)]
struct Frame {
    camera: Matrix,
    sun_view: Matrix,
    eye: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    sun: [f32; 4],
}

struct Clock {
    trusted: ID3D11Query,
    time: ID3D11Query,
}

struct Scene {
    context: ID3D11DeviceContext,
    constants: ID3D11Buffer,
    shadow_vs: ID3D11VertexShader,
    scene_vs: ID3D11VertexShader,
    scene_ps: ID3D11PixelShader,
    full_vs: ID3D11VertexShader,
    finish_ps: ID3D11PixelShader,
    shadow_depth: ID3D11DepthStencilView,
    shadow_view: ID3D11ShaderResourceView,
    depth: ID3D11DepthStencilView,
    color: ID3D11RenderTargetView,
    color_view: ID3D11ShaderResourceView,
    picture: ID3D11RenderTargetView,
    clocks: Vec<Clock>,
    device: ID3D11Device,
}

impl Scene {
    fn new(adapter: &IDXGIAdapter1) -> Result<Self> {
        // SAFETY: as descrições e os ponteiros de saída vivem durante cada chamada.
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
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
            let context = context.context("DirectX sem placa")?;

            let vertex = |entry| -> Result<ID3D11VertexShader> {
                let code = compile(SCENE, entry, s!("vs_5_0"))?;
                let mut shader = None;
                device.CreateVertexShader(bytes(&code), None, Some(&mut shader))?;
                shader.context("sombreador vazio")
            };
            let pixel = |entry| -> Result<ID3D11PixelShader> {
                let code = compile(SCENE, entry, s!("ps_5_0"))?;
                let mut shader = None;
                device.CreatePixelShader(bytes(&code), None, Some(&mut shader))?;
                shader.context("sombreador vazio")
            };
            let target =
                |format, bind: D3D11_BIND_FLAG| texture(&device, WIDTH, HEIGHT, format, bind);
            let color_flags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
            let color = target(DXGI_FORMAT_R16G16B16A16_FLOAT, color_flags)?;
            let picture = target(DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_BIND_RENDER_TARGET)?;
            let depth = target(DXGI_FORMAT_D32_FLOAT, D3D11_BIND_DEPTH_STENCIL)?;
            let shadow = texture(
                &device,
                SHADOW,
                SHADOW,
                DXGI_FORMAT_R32_TYPELESS,
                D3D11_BIND_DEPTH_STENCIL | D3D11_BIND_SHADER_RESOURCE,
            )?;
            let (mut constants, mut shadow_depth, mut shadow_view) = (None, None, None);
            let (mut depth_view, mut color_target, mut color_view, mut picture_target) =
                (None, None, None, None);
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Frame>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut constants),
            )?;
            device.CreateDepthStencilView(
                &shadow,
                Some(&D3D11_DEPTH_STENCIL_VIEW_DESC {
                    Format: DXGI_FORMAT_D32_FLOAT,
                    ViewDimension: D3D11_DSV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                }),
                Some(&mut shadow_depth),
            )?;
            device.CreateShaderResourceView(
                &shadow,
                Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_R32_FLOAT,
                    ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV {
                            MostDetailedMip: 0,
                            MipLevels: 1,
                        },
                    },
                }),
                Some(&mut shadow_view),
            )?;
            device.CreateDepthStencilView(&depth, None, Some(&mut depth_view))?;
            device.CreateRenderTargetView(&color, None, Some(&mut color_target))?;
            device.CreateShaderResourceView(&color, None, Some(&mut color_view))?;
            device.CreateRenderTargetView(&picture, None, Some(&mut picture_target))?;

            let clamp = |filter, compare| D3D11_SAMPLER_DESC {
                Filter: filter,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: compare,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let (mut compare, mut linear) = (None, None);
            device.CreateSamplerState(
                &clamp(
                    D3D11_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT,
                    D3D11_COMPARISON_LESS_EQUAL,
                ),
                Some(&mut compare),
            )?;
            device.CreateSamplerState(
                &clamp(D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_COMPARISON_NEVER),
                Some(&mut linear),
            )?;
            // Mostra os dois lados: as esferas são fechadas e o lado de trás também dá trabalho.
            let mut both_sides = None;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut both_sides),
            )?;
            context.RSSetState(both_sides.as_ref());
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetConstantBuffers(0, Some(std::slice::from_ref(&constants)));
            context.PSSetConstantBuffers(0, Some(std::slice::from_ref(&constants)));
            context.PSSetSamplers(0, Some(&[compare, linear]));

            let query = |kind| -> Result<ID3D11Query> {
                let about = D3D11_QUERY_DESC {
                    Query: kind,
                    MiscFlags: 0,
                };
                let mut query = None;
                device.CreateQuery(&about, Some(&mut query))?;
                query.context("relógio da placa indisponível")
            };
            let clocks = (0..AHEAD)
                .map(|_| {
                    Ok(Clock {
                        trusted: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
                        time: query(D3D11_QUERY_TIMESTAMP)?,
                    })
                })
                .collect::<Result<_>>()?;
            let view = "imagem não criada";
            Ok(Self {
                constants: constants.context(view)?,
                shadow_vs: vertex(s!("shadow_vs"))?,
                scene_vs: vertex(s!("scene_vs"))?,
                scene_ps: pixel(s!("scene_ps"))?,
                full_vs: vertex(s!("full_vs"))?,
                finish_ps: pixel(s!("finish_ps"))?,
                shadow_depth: shadow_depth.context(view)?,
                shadow_view: shadow_view.context(view)?,
                depth: depth_view.context(view)?,
                color: color_target.context(view)?,
                color_view: color_view.context(view)?,
                picture: picture_target.context(view)?,
                clocks,
                context,
                device,
            })
        }
    }

    /// Desenha até o tempo acabar e entrega a duração de cada quadro, em ms.
    fn play(&self, probe: &Probe, duration: Duration, mut frame: impl FnMut(f64)) -> Result<()> {
        let start = Instant::now();
        let mut last = None;
        let mut sent = 0;
        let mut read = 0;
        loop {
            let more = start.elapsed() < duration && !probe.stopped();
            if more {
                let clock = &self.clocks[sent % AHEAD];
                // SAFETY: consultas e contexto são deste aparelho e desta thread.
                unsafe {
                    self.context.Begin(&clock.trusted);
                    self.draw(start.elapsed().as_secs_f32());
                    self.context.End(&clock.time);
                    self.context.End(&clock.trusted);
                    self.context.Flush();
                }
                sent += 1;
                if sent < AHEAD {
                    continue;
                }
            }
            if read == sent {
                break;
            }
            let now = self.finished_at(&self.clocks[read % AHEAD])?;
            read += 1;
            if let (Some(before), Some(now)) = (last, now) {
                frame(now - before);
            }
            last = now;
        }
        probe.check()
    }

    /// Quando o quadro acabou, em ms no relógio da placa. `None` se o relógio mudou no meio.
    fn finished_at(&self, clock: &Clock) -> Result<Option<f64>> {
        let time: u64 = self.wait(&clock.time)?;
        let trusted: D3D11_QUERY_DATA_TIMESTAMP_DISJOINT = self.wait(&clock.trusted)?;
        let valid = !trusted.Disjoint.as_bool() && trusted.Frequency > 0;
        Ok(valid.then_some(time as f64 * 1000.0 / trusted.Frequency as f64))
    }

    fn wait<T: Default>(&self, query: &ID3D11Query) -> Result<T> {
        let mut value = T::default();
        loop {
            // SAFETY: `value` tem o tamanho que esse tipo de consulta escreve. A chamada direta é
            // porque a versão pronta trata "ainda não acabou" (S_FALSE) como sucesso.
            let state = unsafe {
                (Interface::vtable(&self.context).GetData)(
                    self.context.as_raw(),
                    query.as_raw(),
                    (&raw mut value).cast(),
                    size_of::<T>() as u32,
                    0,
                )
            };
            if state != S_FALSE {
                state
                    .ok()
                    .map_err(|error| anyhow!("a placa de vídeo parou de responder: {error}"))?;
                return Ok(value);
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Os pontos da imagem de um momento da cena.
    fn pixels(&self, seconds: f32) -> Result<Vec<u8>> {
        // SAFETY: a cópia tem as medidas da imagem, e só é lida enquanto está mapeada.
        unsafe {
            self.draw(seconds);
            let about = D3D11_TEXTURE2D_DESC {
                Width: WIDTH,
                Height: HEIGHT,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            };
            let mut copy = None;
            self.device.CreateTexture2D(&about, None, Some(&mut copy))?;
            let copy = copy.context("imagem não criada")?;
            self.context
                .CopyResource(&copy, &self.picture.GetResource()?);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
            for row in 0..HEIGHT as usize {
                let line = map.pData.cast::<u8>().add(row * map.RowPitch as usize);
                pixels.extend_from_slice(std::slice::from_raw_parts(line, WIDTH as usize * 4));
            }
            self.context.Unmap(&copy, 0);
            Ok(pixels)
        }
    }

    unsafe fn draw(&self, seconds: f32) {
        let frame = view_at(seconds);
        let context = &self.context;
        // SAFETY: tudo aqui foi criado neste aparelho e vive tanto quanto a cena.
        unsafe {
            context.UpdateSubresource(
                &self.constants,
                0,
                None,
                (&raw const frame).cast::<c_void>(),
                0,
                0,
            );
            context.PSSetShaderResources(0, Some(&[None, None]));

            context.OMSetRenderTargets(None, &self.shadow_depth);
            context.ClearDepthStencilView(&self.shadow_depth, D3D11_CLEAR_DEPTH.0, 1.0, 0);
            size(context, SHADOW, SHADOW);
            context.VSSetShader(&self.shadow_vs, None);
            context.PSSetShader(None::<&ID3D11PixelShader>, None);
            context.DrawInstanced(VERTICES, INSTANCES, 0, 0);

            context.OMSetRenderTargets(Some(&[Some(self.color.clone())]), &self.depth);
            context.PSSetShaderResources(0, Some(&[Some(self.shadow_view.clone())]));
            context.ClearRenderTargetView(&self.color, &[0.10, 0.13, 0.20, FAR]);
            context.ClearDepthStencilView(&self.depth, D3D11_CLEAR_DEPTH.0, 1.0, 0);
            size(context, WIDTH, HEIGHT);
            context.VSSetShader(&self.scene_vs, None);
            context.PSSetShader(&self.scene_ps, None);
            context.DrawInstanced(VERTICES, INSTANCES, 0, 0);

            context.OMSetRenderTargets(
                Some(&[Some(self.picture.clone())]),
                None::<&ID3D11DepthStencilView>,
            );
            context.PSSetShaderResources(1, Some(&[Some(self.color_view.clone())]));
            context.VSSetShader(&self.full_vs, None);
            context.PSSetShader(&self.finish_ps, None);
            context.Draw(3, 0);
        }
    }
}

unsafe fn size(context: &ID3D11DeviceContext, width: u32, height: u32) {
    let area = D3D11_VIEWPORT {
        Width: width as f32,
        Height: height as f32,
        MaxDepth: 1.0,
        ..Default::default()
    };
    // SAFETY: a área vive durante a chamada.
    unsafe { context.RSSetViewports(Some(&[area])) };
}

fn texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    bind: D3D11_BIND_FLAG,
) -> Result<ID3D11Texture2D> {
    let about = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind.0 as u32,
        ..Default::default()
    };
    let mut texture = None;
    // SAFETY: a descrição e a saída vivem durante a chamada.
    unsafe { device.CreateTexture2D(&about, None, Some(&mut texture)) }?;
    texture.context("imagem não criada")
}

pub fn compile(source: &str, entry: PCSTR, model: PCSTR) -> Result<ID3DBlob> {
    let (mut code, mut problem) = (None, None);
    // SAFETY: o texto e as saídas vivem durante a chamada.
    let result = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            None,
            None,
            None,
            entry,
            model,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut problem),
        )
    };
    if let Err(error) = result {
        // SAFETY: a mensagem é do compilador e vive até o fim deste bloco.
        let text = problem.map(|p| unsafe { String::from_utf8_lossy(bytes(&p)).into_owned() });
        bail!(
            "montar o programa da placa: {}",
            text.unwrap_or(error.to_string())
        );
    }
    code.context("programa da placa vazio")
}

pub unsafe fn bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: o bloco pertence a `blob`, que vive tanto quanto a fatia.
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    }
}

/// Linhas vezes coluna, como `scene.hlsl` lê.
type Matrix = [[f32; 4]; 4];
type Vector = [f32; 3];

/// O caminho da câmera depende só do tempo: todo PC vê as mesmas partes da cena.
fn view_at(seconds: f32) -> Frame {
    let turn = seconds * 0.12;
    let eye = [
        turn.cos() * 26.0,
        5.0 + 2.5 * (seconds * 0.21).sin(),
        turn.sin() * 26.0,
    ];
    let (right, up, forward) = axes(eye, [0.0, 1.0, 0.0]);
    let half_height = 0.55f32;
    let half_width = half_height * WIDTH as f32 / HEIGHT as f32;
    let near = 0.1;
    let depth = FAR * 2.0 / (FAR * 2.0 - near);
    let perspective = [
        [1.0 / half_width, 0.0, 0.0, 0.0],
        [0.0, 1.0 / half_height, 0.0, 0.0],
        [0.0, 0.0, depth, -near * depth],
        [0.0, 0.0, 1.0, 0.0],
    ];
    let sun = normalize([0.55, 0.62, 0.35]);
    let sun_eye = sun.map(|v| v * 100.0);
    let (sun_right, sun_up, sun_forward) = axes(sun_eye, [0.0; 3]);
    // Luz paralela: uma caixa de 170 m de lado e 200 m de fundo.
    let flat = [
        [1.0 / 85.0, 0.0, 0.0, 0.0],
        [0.0, 1.0 / 85.0, 0.0, 0.0],
        [0.0, 0.0, 1.0 / 200.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let four = |[x, y, z]: Vector, w| [x, y, z, w];
    Frame {
        camera: multiply(&perspective, &look(eye, right, up, forward)),
        sun_view: multiply(&flat, &look(sun_eye, sun_right, sun_up, sun_forward)),
        eye: four(eye, seconds),
        right: four(right, half_width),
        up: four(up, half_height),
        forward: four(forward, 0.0),
        sun: four(sun, 0.0),
    }
}

fn axes(eye: Vector, target: Vector) -> (Vector, Vector, Vector) {
    let forward = normalize([0, 1, 2].map(|i| target[i] - eye[i]));
    let right = normalize(cross([0.0, 1.0, 0.0], forward));
    (right, cross(forward, right), forward)
}

fn look(eye: Vector, right: Vector, up: Vector, forward: Vector) -> Matrix {
    let row = |axis: Vector| [axis[0], axis[1], axis[2], -dot(axis, eye)];
    [row(right), row(up), row(forward), [0.0, 0.0, 0.0, 1.0]]
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [[0.0; 4]; 4];
    for (row, out) in a.iter().zip(&mut out) {
        for (column, out) in out.iter_mut().enumerate() {
            *out = row.iter().zip(b).map(|(v, line)| v * line[column]).sum();
        }
    }
    out
}

fn dot(a: Vector, b: Vector) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: Vector) -> Vector {
    let length = dot(v, v).sqrt();
    v.map(|v| v / length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_looks_at_the_middle() {
        let frame = view_at(3.0);
        let project = |point: [f32; 4]| -> Vec<f32> {
            frame
                .camera
                .iter()
                .map(|row| row.iter().zip(point).map(|(a, b)| a * b).sum())
                .collect()
        };
        let middle = project([0.0, 1.0, 0.0, 1.0]);
        assert!(middle[0].abs() < 1e-3 && middle[1].abs() < 1e-3);
        assert!(middle[3] > 20.0 && middle[2] / middle[3] < 1.0);
        assert!(project([0.0, 2.0, 0.0, 1.0])[1] > 0.0);
    }

    #[test]
    fn screen_shows_average_and_slowest_frame() {
        if best_adapter(None).is_err() {
            return;
        }
        let probe = Probe::default();
        let (Score::Gpu { average_fps, .. }, _) = run(&probe, Duration::from_millis(1200)).unwrap()
        else {
            panic!("outra peça");
        };
        let live = probe.live();
        let (now, so_far) = (live.value.unwrap(), live.frame_ms.unwrap());
        assert!(now > 0.0 && now <= so_far.max && so_far.average <= so_far.max);
        let final_ms = 1000.0 / average_fps;
        assert!((so_far.average / final_ms - 1.0).abs() < 0.5);
        let slowest = live.worst.iter().copied().fold(0.0, f32::max);
        assert!(so_far.max as f32 <= slowest);
    }

    /// Alguns quadros de verdade. Com `COOLHEAD_CENA`, salva a imagem (BMP) nesse caminho.
    #[test]
    fn scene_draws_a_picture() {
        let Ok((adapter, _)) = best_adapter(None) else {
            return;
        };
        let scene = Scene::new(&adapter).unwrap();
        let mut frames = Vec::new();
        // Sem placa de vídeo, um PC ocupado pode não acabar nenhum quadro no tempo mais curto.
        for ms in [1_200, 20_000] {
            if frames.is_empty() {
                scene
                    .play(&Probe::default(), Duration::from_millis(ms), |ms| {
                        frames.push(ms);
                    })
                    .unwrap();
            }
        }
        assert!(
            !frames.is_empty() && frames.iter().all(|ms| *ms > 0.0),
            "{frames:?}"
        );

        let pixels = scene.pixels(4.0).unwrap();
        let (dark, bright) = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .fold((255, 0), |(dark, bright), p| {
                (p[1].min(dark), p[1].max(bright))
            });
        assert!(bright - dark > 60, "imagem sem conteúdo: {dark} a {bright}");
        if let Ok(path) = std::env::var("COOLHEAD_CENA") {
            let mut file = b"BM".to_vec();
            for value in [54 + pixels.len() as u32, 0, 54, 40, WIDTH] {
                file.extend(value.to_le_bytes());
            }
            // Altura negativa: a primeira linha é a de cima.
            file.extend((-(HEIGHT as i32)).to_le_bytes());
            file.extend([1, 0, 32, 0]);
            file.extend([0; 24]);
            file.extend(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[2], p[1], p[0], 255]),
            );
            std::fs::write(path, file).unwrap();
        }
    }

    #[test]
    fn the_same_moment_always_draws_the_same_picture() {
        const NOBODY: u32 = 0xFFFF_FFFF;
        assert!(is_steady(NOBODY, Duration::ZERO).is_err());
        let Ok((adapter, _)) = best_adapter(None) else {
            return;
        };
        // SAFETY: a placa vive durante a chamada.
        let vendor = unsafe { adapter.GetDesc1() }.unwrap().VendorId;
        assert!(is_steady(vendor, Duration::from_millis(900)).unwrap());
        let scene = Scene::new(&adapter).unwrap();
        assert!(scene.pixels(4.0).unwrap() != scene.pixels(11.0).unwrap());
    }
}
