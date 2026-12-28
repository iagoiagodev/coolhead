// Desenha os triângulos do imgui.

cbuffer Screen : register(b0) {
    // Leva pixels para o espaço de -1 a 1 da tela.
    float2 scale;
    // 1 quando a tela espera luz linear.
    float is_linear;
    float unused;
};
Texture2D image : register(t0);
SamplerState image_sampler : register(s0);

struct Vertex {
    float4 position : SV_POSITION;
    float2 uv : TEXCOORD0;
    float4 color : COLOR0;
};

Vertex point_main(float2 position : POSITION, float2 uv : TEXCOORD0, float4 color : COLOR0) {
    Vertex result;
    result.position = float4(position.x * scale.x - 1, 1 - position.y * scale.y, 0, 1);
    result.uv = uv;
    result.color = is_linear > 0.5 ? float4(pow(color.rgb, 2.2), color.a) : color;
    return result;
}

float4 paint_main(Vertex input) : SV_TARGET {
    return input.color * image.Sample(image_sampler, input.uv);
}
