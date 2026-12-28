// Desenha os triângulos do imgui. `overlay.spv` sai daqui, com o naga 27.

struct Screen {
    // Leva pixels para o espaço de -1 a 1 do Vulkan.
    scale: vec2<f32>,
    // 1 quando a tela converte para sRGB sozinha.
    linear: f32,
}
var<push_constant> screen: Screen;

struct Point {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn point(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
) -> Point {
    let light = select(color.rgb, pow(color.rgb, vec3<f32>(2.2)), screen.linear > 0.5);
    return Point(vec4<f32>(position * screen.scale - 1.0, 0.0, 1.0), uv, vec4<f32>(light, color.a));
}

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;

@fragment
fn paint(in: Point) -> @location(0) vec4<f32> {
    return in.color * textureSample(image, smooth_sampler, in.uv);
}
