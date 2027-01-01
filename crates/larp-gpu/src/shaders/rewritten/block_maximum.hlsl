// SPDX-License-Identifier: GPL-3.0-or-later

// 5c6224a6bc3a4066: the largest number of each block of 16 x 16 texels, as one texel.
//
// Written by hand for Tequila (recompdev, GPL-3.0-or-later). Changed on 2027-01-01 for Satella Launcher: the views and constants are
// those of our own translation.
//
// The translation reduces 8 x 8 texels in every 64 lanes, elects a lane for each and folds the four results across a quad. All of that is one
// maximum over the group, so each wave folds its texels and adds one word to group memory.

cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[1]; };
static const Texture2D<float4> source = ResourceDescriptorHeap[inlineRows[0].x];
static const RWTexture2D<float4> target = ResourceDescriptorHeap[inlineRows[0].y];

groupshared uint groupMax;

// Unsigned order that matches float order. NaN goes below everything, as
// FMax passes over it. The zero that group memory starts with unpacks to NaN,
// which is also what the title gives when every texel is NaN.
uint pack(float v)
{
    uint u = asuint(v);
    if ((u & 0x7fffffffu) > 0x7f800000u)
        return 0u;
    return u ^ (uint(int(u) >> 31) | 0x80000000u);
}

float unpack(uint key)
{
    return asfloat(key ^ (uint(int(~key) >> 31) | 0x80000000u));
}

[WaveSize(32)]
[numthreads(256, 1, 1)]
void main(uint3 group : SV_GroupID, uint index : SV_GroupIndex)
{
    groupMax = 0u;

    // Consecutive threads cover an 8x4 rectangle.
    uint2 local = uint2((index & 7u) | ((index >> 4) & 8u), (index >> 3) & 15u);
    float waveMax = WaveActiveMax(source.Load(int3(group.xy * 16u + local, 0)).x);

    GroupMemoryBarrierWithGroupSync();
    if (WaveIsFirstLane())
        InterlockedMax(groupMax, pack(waveMax));
    GroupMemoryBarrierWithGroupSync();

    if (index == 0u) {
        target[group.xy] = unpack(groupMax).xxxx;
    }
}
