// Cena própria do Coolhead: um campo de esferas com 32 luzes, sombras e neblina.
// Tudo é calculado aqui, sem modelo nem textura de fora.

cbuffer Frame : register(b0)
{
    row_major float4x4 camera;
    row_major float4x4 sun_view;
    float4 eye;     // posição, segundos
    float4 right;   // direção, meia largura da imagem a 1 m
    float4 up;      // direção, meia altura da imagem a 1 m
    float4 forward;
    float4 sun;     // direção até a luz
};

Texture2D<float> shadow_map : register(t0);
Texture2D<float4> scene : register(t1);
SamplerComparisonState shadow_sampler : register(s0);
SamplerState linear_sampler : register(s1);

static const uint COLUMNS = 48;
static const uint SEGMENTS = 48;
static const uint RINGS = 24;
static const uint LIGHTS = 32;
static const float PI = 3.14159265;
static const float FAR = 120.0;

float hash(float n) { return frac(sin(n * 12.9898) * 43758.5453); }

float noise(float3 p)
{
    float3 cell = floor(p), f = frac(p);
    f = f * f * (3.0 - 2.0 * f);
    float n = dot(cell, float3(1.0, 57.0, 113.0));
    return lerp(
        lerp(lerp(hash(n), hash(n + 1.0), f.x), lerp(hash(n + 57.0), hash(n + 58.0), f.x), f.y),
        lerp(lerp(hash(n + 113.0), hash(n + 114.0), f.x), lerp(hash(n + 170.0), hash(n + 171.0), f.x), f.y),
        f.z);
}

float layers(float3 p)
{
    float sum = 0.0, weight = 0.5;
    for (int i = 0; i < 5; i++) { sum += noise(p) * weight; p *= 2.03; weight *= 0.5; }
    return sum;
}

struct Vertex
{
    float4 clip : SV_Position;
    float3 world : POSITION0;
    float3 normal : NORMAL0;
    nointerpolation float material : TEXCOORD0;
};

// A última instância é o chão.
void place(uint vertex, uint instance, out float3 world, out float3 normal, out float material)
{
    static const uint2 CORNERS[6] = { uint2(0,0), uint2(1,0), uint2(0,1), uint2(0,1), uint2(1,0), uint2(1,1) };
    uint2 corner = CORNERS[vertex % 6];
    material = float(instance);
    if (instance == COLUMNS * COLUMNS)
    {
        float2 side = (float2(corner) * 2.0 - 1.0) * 200.0 * (vertex < 6);
        world = float3(side.x, 0.0, side.y);
        normal = float3(0.0, 1.0, 0.0);
        return;
    }
    uint quad = vertex / 6;
    float2 at = float2(quad % SEGMENTS + corner.x, quad / SEGMENTS + corner.y);
    float around = at.x / SEGMENTS * 2.0 * PI, down = at.y / RINGS * PI;
    normal = float3(sin(down) * cos(around), cos(down), sin(down) * sin(around));
    float2 spot = float2(instance % COLUMNS, instance / COLUMNS) - COLUMNS * 0.5;
    float size = 0.35 + 0.65 * hash(material + 3.0);
    float bounce = abs(sin(eye.w * (0.6 + hash(material)) + material)) * 1.6;
    float2 shift = float2(hash(material + 7.0), hash(material + 11.0)) - 0.5;
    world = normal * size + float3(spot.x * 2.4 + shift.x, size + bounce, spot.y * 2.4 + shift.y);
}

Vertex scene_vs(uint vertex : SV_VertexID, uint instance : SV_InstanceID)
{
    Vertex o;
    place(vertex, instance, o.world, o.normal, o.material);
    o.clip = mul(camera, float4(o.world, 1.0));
    return o;
}

float4 shadow_vs(uint vertex : SV_VertexID, uint instance : SV_InstanceID) : SV_Position
{
    float3 world, normal;
    float material;
    place(vertex, instance, world, normal, material);
    return mul(sun_view, float4(world, 1.0));
}

float lit(float3 world, int reach)
{
    float4 at = mul(sun_view, float4(world, 1.0));
    float2 uv = at.xy * float2(0.5, -0.5) + 0.5;
    if (any(uv < 0.0) || any(uv > 1.0)) return 1.0;
    float sum = 0.0;
    for (int y = -reach; y <= reach; y++)
        for (int x = -reach; x <= reach; x++)
            sum += shadow_map.SampleCmpLevelZero(shadow_sampler, uv + float2(x, y) / 4096.0, at.z - 0.0015);
    return sum / ((2 * reach + 1) * (2 * reach + 1));
}

float3 palette(float n) { return 0.55 + 0.45 * cos(6.2831 * (n + float3(0.0, 0.33, 0.62))); }

float4 scene_ps(Vertex i) : SV_Target
{
    float3 to_eye = eye.xyz - i.world;
    float far = length(to_eye);
    float3 view = to_eye / far, normal = normalize(i.normal);
    float ground = i.material == float(COLUMNS * COLUMNS);
    float3 grain = float3(layers(i.world * 3.1), layers(i.world * 3.1 + 40.0), layers(i.world * 3.1 + 80.0));
    normal = normalize(normal + (grain - 0.48) * lerp(0.35, 0.25, ground));
    float3 base = ground ? 0.09 + 0.12 * grain.x : palette(hash(i.material)) * (0.45 + 0.6 * grain.x);
    float shine = lerp(24.0, 160.0, hash(i.material + 21.0));

    float sunlight = saturate(dot(normal, sun.xyz)) * lit(i.world, 2);
    float gloss = pow(saturate(dot(normal, normalize(sun.xyz + view))), shine);
    float3 color = base * (float3(0.05, 0.07, 0.11) + sunlight * float3(1.5, 1.2, 0.9)) + gloss * sunlight;
    for (uint n = 0; n < LIGHTS; n++)
    {
        float turn = eye.w * (0.2 + 0.3 * hash(n + 0.5)) + n * 2.4, wide = 4.0 + n * 1.3;
        float3 way = float3(cos(turn) * wide, 1.6 + sin(turn * 2.0), sin(turn) * wide) - i.world;
        float square = dot(way, way);
        way /= sqrt(square);
        float fall = 3.0 / (1.0 + square * 0.8);
        float glint = pow(saturate(dot(normal, normalize(way + view))), shine);
        color += palette(n * 0.173) * fall * (base * saturate(dot(normal, way)) + glint);
    }
    return float4(color, far);
}

float4 full_vs(uint vertex : SV_VertexID) : SV_Position
{
    return float4(float2((vertex << 1) & 2, vertex & 2) * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
}

// Sombra de contato e raios de luz na neblina.
float4 finish_ps(float4 at : SV_Position) : SV_Target
{
    float2 size;
    scene.GetDimensions(size.x, size.y);
    float2 uv = at.xy / size, screen = uv * float2(2.0, -2.0) + float2(-1.0, 1.0);
    float3 ray = normalize(forward.xyz + right.xyz * screen.x * right.w + up.xyz * screen.y * up.w);
    float4 pixel = scene.SampleLevel(linear_sampler, uv, 0);
    float far = min(pixel.a, FAR);
    float start = hash(dot(at.xy, float2(1.0, 91.7)) * 0.013);

    float closed = 0.0;
    for (int n = 0; n < 24; n++)
    {
        float turn = (n + start) * 2.39996, wide = sqrt((n + 0.5) / 24.0) * 0.55 / max(far, 1.0);
        float near = far - scene.SampleLevel(linear_sampler, uv + float2(cos(turn), sin(turn)) * wide, 0).a;
        closed += near > 0.03 && near < 1.2;
    }
    float3 color = pixel.rgb * (1.0 - closed / 24.0 * 0.7);

    static const int STEPS = 48;
    float reach = min(far, 60.0), beam = 0.0;
    for (int s = 0; s < STEPS; s++)
    {
        float3 spot = eye.xyz + ray * reach * (s + start) / STEPS;
        beam += lit(spot, 0) * exp(-spot.y * 0.25) * (0.5 + noise(spot * 0.6 + eye.w * 0.3));
    }
    float mist = 1.0 - exp(-far * 0.022);
    float glow = pow(saturate(dot(ray, sun.xyz)), 6.0);
    color = lerp(color, float3(0.10, 0.13, 0.20), mist);
    color += beam / STEPS * reach * 0.006 * lerp(float3(0.5, 0.6, 0.9), float3(1.6, 1.1, 0.7), glow);
    color = color * (2.51 * color + 0.03) / (color * (2.43 * color + 0.59) + 0.14);
    return float4(pow(saturate(color), 1.0 / 2.2), 1.0);
}
