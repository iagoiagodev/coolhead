// Grava um desenho que dá para refazer pela posição, e depois confere bit por bit.
// Cada linha de execução cuida de 16 bytes.
cbuffer Job : register(b0)
{
    uint seed;
    uint flip; // 0 ou tudo 1: na segunda volta, cada bit guarda o contrário.
    uint fault; // Só no teste automático: troca um bit de propósito.
    uint unused;
};
RWByteAddressBuffer block : register(u0);
RWByteAddressBuffer wrong : register(u1);

uint4 pattern(uint index)
{
    uint4 value = (index * 4 + uint4(0, 1, 2, 3)) ^ seed;
    value = (value ^ (value >> 16)) * 0x45d9f3b;
    value = (value ^ (value >> 16)) * 0x45d9f3b;
    return value ^ (value >> 16) ^ flip;
}

[numthreads(1024, 1, 1)]
void fill(uint3 id : SV_DispatchThreadID)
{
    uint4 value = pattern(id.x);
    if (fault != 0 && id.x == 12345)
        value.y ^= 4;
    block.Store4(id.x * 16, value);
}

[numthreads(1024, 1, 1)]
void check(uint3 id : SV_DispatchThreadID)
{
    uint4 bits = countbits(block.Load4(id.x * 16) ^ pattern(id.x));
    uint total = bits.x + bits.y + bits.z + bits.w;
    if (total != 0)
        wrong.InterlockedAdd(0, total);
}
