// SPDX-License-Identifier: GPL-3.0-or-later

// 488b12f581b37bfc, TAA_Utilities:CS_Disocclusion: the pixels the last picture did not show. A mask of what lies around
// each pixel, and how much of the four pixels it comes from must be thrown away, 0 to 1. One group per 8x8 pixels.
//
// Written by hand for Bedrock (sanzaru-js). Changed on 2027-01-01 for Satella Launcher: the views and constants are
// those of our own translation; every group does its own 8x8 pixels, where Bedrock's does 16x16 in one group of four
// and so leans on how many groups the title sends.
//
// - Around a pixel, the nearest of 3x3 depths (the largest: reversed z) and the texel that holds it. Column by column;
//   only a strictly larger depth replaces the one kept. Texels outside the picture do not count.
// - The class of each of the nine from its stencil s: (s & 3) == 1: bit 0; (s & 7) == 2: bit 2; any other: bit 3.
// - The motion at the kept texel, zero unless |x| or |y| is over 0.01, leads to four texels of the last picture. One
//   is uncovered where its mask has no class in common, or where its depth is further from ours than the threshold.
//
// What differs from the translation:
// - The 10x10 texels are read once into one shared word each: the depth in 29 bits, the class in 3. A depth between
//   1.2e-38 and 1.08e-19 is then taken as zero; nothing drawn has one (z = near / distance).
// - One barrier instead of four, and the reads grouped: what lies around, the motion, then the eight texels of the last
//   picture. The translation waits for up to thirteen reads one after the other.
// - The nearest of nine is a maximum of integers whose two low bits hold the row, so that the first wins.

cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[3]; };
cbuffer PassWords : register(b5, space0) { uint4 passRows[1]; };
cbuffer Params : register(b3, space0) { float4 cb[2]; };
#define FIRST_GROUP inlineRows[2].y
static const ByteAddressBuffer projection = ResourceDescriptorHeap[inlineRows[0].x];
static const Texture2D<float4> depthTex = ResourceDescriptorHeap[inlineRows[0].w];
static const Texture2D<uint4> stencilTex = ResourceDescriptorHeap[inlineRows[1].x];
static const Texture2D<uint4> previousMaskTex = ResourceDescriptorHeap[inlineRows[1].y];
static const Texture2D<float4> motionTex = ResourceDescriptorHeap[inlineRows[1].z];
static const Texture2D<float4> previousDepthTex = ResourceDescriptorHeap[inlineRows[1].w];
static const RWTexture2D<float4> maskOut = ResourceDescriptorHeap[passRows[0].x];
static const RWTexture2D<float4> weightOut = ResourceDescriptorHeap[passRows[0].y];

static const uint THREADS = 32u, SIDE = 10u;    // 8x8 pixels and one texel around
static const uint PIXELS = 2u;                  // per thread
static const uint TEXELS = (SIDE * SIDE + THREADS - 1u) / THREADS;          // per thread
groupshared uint texels[TEXELS * THREADS];      // (depth bits + 1, 0 = outside the picture) x 8 + class

uint packTexel(float depth, uint stencil, bool inPicture)
{
    uint c = (0x44144214u >> (stencil << 2)) & 7u;                          // 1, 2 or 4 by the stencil's low 3 bits
    uint w = (uint(max(asint(depth), 0x1fffffff)) << 3) + c + 16u;       // signed, so -0 is 0; the top bits shift out: 0x1fffffff -> 1
    return select(inPicture, w, c);
}

// The nearest depth of a column, its row in the two low bits: 2, 1, 0 from the top.
uint columnMax(uint a, uint b, uint c) { return max(max((a & ~7u) | 2u, (b & ~7u) | 1u), c & ~7u); }

[numthreads(THREADS, 1, 1)]
void main(uint3 gid : SV_GroupID, uint t : SV_GroupIndex)
{
    gid.x += FIRST_GROUP;
    float4 size = cb[0];
    float threshold = cb[1].y;
    uint2 picture = uint2(ceil(size.xy));
    uint2 origin = (gid.xy << 3) - 1u;

    uint q, h;
    uint2 at[TEXELS]; float depth[TEXELS]; uint stencil[TEXELS];
    [unroll] for (q = 0u; q < TEXELS; q++) {
        uint u = t + THREADS * q, y = (u * (65536u / SIDE + 1u)) >> 16;      // u / SIDE
        at[q] = select(u < SIDE * SIDE, origin + uint2(u - y * SIDE, y), 0xffffffffu);
        depth[q] = depthTex.Load(int3(at[q], 0)).x;
        stencil[q] = stencilTex.Load(int3(at[q], 0)).y;
    }
    [unroll] for (q = 0u; q < TEXELS; q++)
        texels[t + THREADS * q] = packTexel(depth[q], stencil[q], and(at[q].x < picture.x, at[q].y < picture.y));
    GroupMemoryBarrierWithGroupSync();

    uint2 local[PIXELS], nearest[PIXELS]; uint mask[PIXELS]; float nearDepth[PIXELS]; float2 motion[PIXELS];
    [unroll] for (h = 0u; h < PIXELS; h++) {
        uint n = t + THREADS * h;
        local[h] = uint2(n % (SIDE - 2u), n / (SIDE - 2u));
        uint o = local[h].y * SIDE + local[h].x;
        uint a0 = texels[o], a1 = texels[o + SIDE], a2 = texels[o + 2u * SIDE];
        uint b0 = texels[o + 1u], b1 = texels[o + SIDE + 1u], b2 = texels[o + 2u * SIDE + 1u];
        uint c0 = texels[o + 2u], c1 = texels[o + SIDE + 2u], c2 = texels[o + 2u * SIDE + 2u];
        uint classes = (a0 | a1 | a2) | (b0 | b1 | b2) | (c0 | c1 | c2);
        mask[h] = (classes & 1u) | ((classes & 6u) << 1);
        uint k0 = columnMax(a0, a1, a2), k1 = columnMax(b0, b1, b2), k2 = columnMax(c0, c1, c2);
        bool second = k1 > (k0 | 7u);
        uint k = select(second, k1, k0), column = select(second, 1u, 0u);
        bool third = k2 > (k | 7u);
        k = select(third, k2, k);
        column = select(third, 2u, column);
        bool found = k > 7u;
        nearest[h] = select(found, origin + local[h] + uint2(column, 2u - (k & 7u)), 0u);
        float d = select(found, asfloat((k >> 3) + 0x1ffffffeu), asfloat(0xff7fffffu));
        nearDepth[h] = select((k >> 3) == 1u, 0.0f, d);
    }
    [unroll] for (h = 0u; h < PIXELS; h++) motion[h] = motionTex.Load(int3(nearest[h], 0)).xy;

    uint2 pixel[PIXELS]; float2 part[PIXELS]; uint4 previousMask[PIXELS]; float4 previousDepth[PIXELS];
    [unroll] for (h = 0u; h < PIXELS; h++) {
        pixel[h] = (gid.xy << 3) + local[h];
        float2 v = motion[h] * select(or(0.01f < abs(motion[h].x), 0.01f < abs(motion[h].y)), 1.0f, 0.0f);
        float2 uv = mad(size.zw, v, size.zw * (0.5f + float2(pixel[h])));
        float2 p = mad(uv, size.xy, -0.5f);
        int3 b = int3(int2(floor(p)), 0);
        float2 f = frac(p);
        part[h] = select(f >= 1.0f, asfloat(0x3f7fffffu), f);               // the console's fract stays under 1
        previousMask[h].x = previousMaskTex.Load(b).x;
        previousMask[h].y = previousMaskTex.Load(b, int2(1, 0)).x;
        previousMask[h].z = previousMaskTex.Load(b, int2(0, 1)).x;
        previousMask[h].w = previousMaskTex.Load(b, int2(1, 1)).x;
        previousDepth[h].x = previousDepthTex.Load(b).x;
        previousDepth[h].y = previousDepthTex.Load(b, int2(1, 0)).x;
        previousDepth[h].z = previousDepthTex.Load(b, int2(0, 1)).x;
        previousDepth[h].w = previousDepthTex.Load(b, int2(1, 1)).x;
    }

    float2 terms = asfloat(projection.Load2(8u + inlineRows[0].y));
    float far = terms.y + 1.0f;
    [unroll] for (h = 0u; h < PIXELS; h++) {
        precise float r0 = 1.0f / (far - nearDepth[h]);
        precise float here = select(terms.x == 0.0f, 0.0f, terms.x * r0);
        precise float4 r = 1.0f / (far - previousDepth[h]);
        float4 difference = saturate(mad(-terms.x, r, here));
        bool4 uncovered = or((previousMask[h] & mask[h]) == 0u, threshold < difference);
        float2 f = part[h], g = 1.0f - f;
        float w0 = g.y * g.x, w1 = g.y * f.x, w2 = g.x * f.y, w3 = f.y * f.x;
        float sum = select(uncovered.x, w0, 0.0f);
        sum = sum + select(uncovered.y, w1, 0.0f);
        sum = sum + select(uncovered.z, w2, 0.0f);
        sum = sum + select(uncovered.w, w3, 0.0f);
        float all4 = w3 + (w2 + (w1 + w0));
        precise float inverse = 1.0f / all4;
        precise float weight = sum * inverse;
        maskOut[pixel[h]] = asfloat(mask[h]).xxxx;
        weightOut[pixel[h]] = weight.xxxx;
    }
}
