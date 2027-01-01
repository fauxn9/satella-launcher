// SPDX-License-Identifier: GPL-3.0-or-later

// bad01f53f53248e5, tiled_lighting:CS_MaterialTilesInitial: the first pass of the lighting by tiles. One group per tile
// of 16x16 pixels, 64 threads of 2x2. Which classes of materials a tile holds, in which of two lists it goes, and for
// each of its quarters the slices of depth and the lights.
//
// Written by hand for Bedrock (sanzaru-js). Changed on 2027-01-01 for Satella Launcher: the views, constants and
// samplers are those of our own translation.
//
// - Pixels with a depth of 0 or less do not count, nor any pixel of a tile marked in `skipTex`.
// - A pixel's class is 5 bits of `classTex`, its lit bit one of `litBits`, its gloss k * (1 - roughness).
// - Written to `pixelOut`: 60 if lit, else 30 if glossy, else 90 in a plain frame or 0, and 5 more for two classes. In
//   a frame that is not plain only four classes are written, by their distance, and two of them by what the material,
//   the mask and the frame say.
// - Per tile the classes it holds, its list, and its state; per quarter the slices of depth its 64 pixels touch and the
//   lowest and highest light of the steps of depth they fall in.
//
// What differs from the translation:
// - It has 61 barriers: it plays the console's wave of 64 with two of 32, which pass each other through group memory
//   every value the console reads once a wave. Here constants are read by each lane, the quarters and the tile are
//   gathered by wave operations, and the two halves of the tile meet once in group memory: one barrier.
// - The four pixels are done together instead of one after the other.
// - What a class is, is a bit of four constants instead of a chain of comparisons for each pixel.
// - Threads are numbered by lane (the first wave is the upper half of the tile), so a quarter is 16 lanes of one wave.

cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[3]; };
cbuffer PassWords : register(b5, space0) { uint4 passRows[8]; };
cbuffer C130 : register(b0, space0) { uint4 c130[158]; };
cbuffer C131 : register(b1, space0) { uint4 c131[14]; };
cbuffer C129 : register(b3, space0) { float4 c129[6]; };
cbuffer C132 : register(b10, space0) { float4 c132[9]; };
cbuffer C133 : register(b11, space0) { uint4 c133[18]; };
static const Buffer<uint> tileBits = ResourceDescriptorHeap[inlineRows[0].x];
static const Buffer<float4> depthBins = ResourceDescriptorHeap[inlineRows[0].y]; // 1024 x (lowest, highest) light, then the greatest depth (half)
static const ByteAddressBuffer roughnessBuf = ResourceDescriptorHeap[inlineRows[0].z];
static const ByteAddressBuffer frameBuf = ResourceDescriptorHeap[inlineRows[1].y];
static const Texture2D<uint4> skipTex = ResourceDescriptorHeap[passRows[0].x];
static const Texture2D<uint4> litBits = ResourceDescriptorHeap[passRows[0].y];   // one column per pixel, one row per tile: 16 bits
static const Texture2D<float4> classTex = ResourceDescriptorHeap[passRows[0].z];
static const Texture2D<float4> materialTex = ResourceDescriptorHeap[passRows[0].w];
static const Texture2D<float4> depthLimitTex = ResourceDescriptorHeap[passRows[1].x];
static const Texture2D<float4> roughnessTex = ResourceDescriptorHeap[passRows[1].y];
static const Texture2D<float4> depthTex = ResourceDescriptorHeap[passRows[1].z];
static const ByteAddressBuffer materials = ResourceDescriptorHeap[passRows[2].x];
static const ByteAddressBuffer lightBuf = ResourceDescriptorHeap[passRows[3].x];
static const ByteAddressBuffer cameraBuf = ResourceDescriptorHeap[passRows[4].x];
static const Texture2D<uint4> maskTex = ResourceDescriptorHeap[passRows[4].w];
static const RWByteAddressBuffer counters = ResourceDescriptorHeap[passRows[5].x];
static const RWBuffer<uint4> tileList = ResourceDescriptorHeap[passRows[5].z];
static const RWTexture2D<float4> pixelOut = ResourceDescriptorHeap[passRows[5].w];
static const RWTexture2D<float4> sliceOut = ResourceDescriptorHeap[passRows[6].x];
static const RWTexture2D<float4> classesOut = ResourceDescriptorHeap[passRows[6].y];
static const RWTexture2D<float4> lowOut = ResourceDescriptorHeap[passRows[6].z];
static const RWTexture2D<float4> highOut = ResourceDescriptorHeap[passRows[6].w];
static const RWTexture2D<float4> stateOut = ResourceDescriptorHeap[passRows[7].x];
SamplerState linearClamp : register(s2, space0);

groupshared uint H[4];      // per half tile: classes, flags

// sets of classes, one bit per class
static const uint RANGE_CLASSES = 0x0C020100u, CODE5_CLASSES = 0x08000020u, GLOSSY_CLASSES = 0x00600000u, OTHER_CLASSES = 0x181C00A0u;
bool4 inSet(uint set, uint4 cls) { return ((set >> cls) & 1) != 0; }

// pixel -> texel of a texture n times smaller (n = 0: the console's result of the conversion by infinity)
uint reduced(uint p, float inverse, uint n) { return n ? (uint)(((float)p + 0.5) * inverse) : max(p, 1) + 1; }

void writePixel(uint2 p, uint v) { precise float f = asfloat(0x37800080u) * (float)v; pixelOut[p] = f.xxxx; }

[WaveSize(32)]
[numthreads(64, 1, 1)]
void main(uint3 gid : SV_GroupID, uint gi : SV_GroupIndex)
{
    gid.x += inlineRows[2].y;
    uint lane = WaveGetLaneIndex(), t = (gi & 32) | lane;
    uint x = gid.x * 8 + (t & 7), y = gid.y * 8 + (t >> 3), px = 2 * x, py = 2 * y;
    uint d128 = inlineRows[1].z, d129 = passRows[4].z, d130 = inlineRows[0].w, d131 = passRows[3].z, d181 = passRows[2].w;
    float2 nearFar = asfloat(cameraBuf.Load2(d129 + 52));
    float4 screen = asfloat(cameraBuf.Load4(d129 + 68));
    uint2 slicesAndScale = frameBuf.Load2(d128 + 1300);
    float2 plainLimits = asfloat(frameBuf.Load2(d128 + 1608));
    bool plain = asfloat(0x3f7fbe77u) > plainLimits.x || asfloat(0x3a83126fu) < plainLimits.y;

    // the four pixels, in the order of a gather: (px, py + 1), (px + 1, py + 1), (px + 1, py), (px, py)
    precise float2 centre = 0.5 + float2(x, y);
    precise float2 stepUv = screen.zw + screen.zw;
    precise float2 uv = centre * stepUv;
    float4 depth = asfloat(asuint(depthTex.GatherRed(linearClamp, uv)) & 0x7fffffffu);
    float inverseScale = 1.0 / (float)slicesAndScale.y;
    uint2 small = uint2(reduced(px, inverseScale, slicesAndScale.y), reduced(py, inverseScale, slicesAndScale.y));
    float depthLimit = depthLimitTex.Load(int3(small, 0)).y;
    uint skipped = 0;
    if (c130[157].z != 0) skipped = skipTex.Load(int3(gid.xy, 0)).x;

    precise float nfProduct = nearFar.y * nearFar.x, nfDelta = nearFar.y - nearFar.x;
    precise float4 inverseZ = mad(nfDelta.xxxx, depth, nearFar.xxxx);
    precise float4 z = nfProduct * (1.0 / inverseZ);
    if (nfProduct == 0) z = 0;

    bool4 ok = depth > 0.0;
    if (skipped != 0) ok = false;
    uint classes = 0; bool4 lit = false, glossy = false; bool other = false;
    if (any(ok))
    {
        uint4 cls = (uint4)(255.0 * classTex.GatherAlpha(linearClamp, uv)) & 31;
        precise float4 smoothness = 1.0 - roughnessTex.GatherAlpha(linearClamp, uv);
        precise float k = 1.0 / (asfloat(0x3f010101u) + (-f16tof32(roughnessBuf.Load(d130 + 504) >> 16)));
        if (isinf(k)) k = abs(k);
        precise float4 r = saturate(k * smoothness);
        uint2 last = frameBuf.Load2(d128 + 900) - 1;
        uint row = min(last.y, gid.y);
        uint2 columns = uint2(litBits.Load(int3(min(last.x, px), row, 0)).x, litBits.Load(int3(min(last.x, px | 1), row, 0)).x);
        uint even = py & 15, odd = even | 1;
        bool4 bit = ((columns.xyyx >> uint4(odd, odd, even, even)) & 1) != 0;
        lit = ok & bit;
        glossy = ok & !bit & ((r > 0.0) | inSet(GLOSSY_CLASSES, cls));
        bool4 written = ok;
        if (!plain)
        {
            written = ok & inSet(RANGE_CLASSES, cls);
            if (any(written))
            {
                float3 range = asfloat(frameBuf.Load3(d128 + 1640));
                precise float4 e0 = screen.y * inverseZ;
                // e0 == e0 only keeps the driver from making one product of two constants of the frame: the translation
                // rounds after each step, and a pixel at the very edge of the range would flip.
                precise float4 e1 = select(e0 == e0, c129[5].y * e0, e0);
                if (c129[5].y == 0.0 || e0.x == 0.0) e1.x = 0.0;                   // the translation keeps the console's
                precise float4 e2 = 1.0 / e1;                                       // 0 x anything = 0 for one pixel only
                precise float4 distance = select(nfProduct == 0.0, 0.0, nfProduct * e2);
                if (e2.x == 0.0) distance.x = 0.0;
                bool4 inside = (range.x <= distance) & (range.z >= distance);
                bool4 undecided = written & inside & ((cls & 30) == 26);
                written = written & !inside;
                if (any(undecided))
                {
                    uint4 material = (uint4)(255.0 * materialTex.GatherAlpha(linearClamp, uv));
                    material = select(cls == 27, material & 15, material);
                    bool4 smoothOne = asfloat(0x3e99999au) < r;
                    [unroll] for (uint i = 0; i < 4; i++) if (undecided[i]) smoothOne[i] = smoothOne[i] && materials.Load(d181 + min(material[i] * 48 + 36, passRows[2].y & ~3u)) == 1; // zero past the end
                    bool frameSays = false;
                    if (maskTex.Load(int3(small, 0)).x == 0)
                    {
                        frameSays = asfloat(frameBuf.Load(d128 + 1624)) == 1.0 || (int)c132[8].w == 0;
                        if (!frameSays) { float4 m = asfloat(lightBuf.Load4(d131 + 300)); frameSays = asfloat(0x38d1b717u) > max(m.w, max(max(m.x, m.y), m.z)); }
                        if (!frameSays && (c133[17].z & 1))
                        {
                            uint tilesX = ((uint)screen.x + 15) >> 4, tilesY = ((uint)screen.y + 15) >> 4;
                            frameSays = (~tileBits[min(tilesX * gid.y + gid.x + ((tilesY * tilesX) << 1), 134217727u)] & 1) != 0;
                        }
                    }
                    written = written | (undecided & (bit | smoothOne | frameSays));
                }
            }
        }
        uint4 code = select(written, select(inSet(CODE5_CLASSES, cls), 5u, 0u), cls);
        uint4 v = select(lit, 60u, select(glossy, 30u, plain ? 90u : 0u)) + code;
        if (written.x) writePixel(uint2(px, py | 1), v.x);
        if (written.y) writePixel(uint2(px | 1, py | 1), v.y);
        if (written.z) writePixel(uint2(px | 1, py), v.z);
        if (written.w) writePixel(uint2(px, py), v.w);
        uint4 codeBit = select(ok, 1u << code, 0u);
        classes = codeBit.x | codeBit.y | codeBit.z | codeBit.w;
        other = any(ok & (code != 0) & inSet(OTHER_CLASSES, cls));
    }

    // depth slices and lights of the 8x8-pixel quarter: 16 lanes of this wave, lane bit 2 says which quarter
    float maxDepth = f16tof32(asuint(depthBins[1024].x) & 0xffffu);
    precise float limit = max(min(depthLimit, nearFar.x), min(max(depthLimit, nearFar.x), maxDepth));
    precise float4 q1 = saturate(z * (1.0 / maxDepth)), q2 = saturate(z * (1.0 / limit));
    uint4 bin = min(1023u, (uint4)(1024.0 * q1));
    precise float4 slice = (float)slicesAndScale.x * q2;
    uint4 sliceBit = select(z <= maxDepth, 1u << (min(slicesAndScale.x - 1, (uint4)slice) & 31), 0u);
    uint slices = sliceBit.x | sliceBit.y | sliceBit.z | sliceBit.w;
    uint2 l0 = asuint(depthBins[bin.x].xy), l1 = asuint(depthBins[bin.y].xy), l2 = asuint(depthBins[bin.z].xy), l3 = asuint(depthBins[bin.w].xy);
    uint low = min(0xffffu, min(min(l0.x, l1.x), min(l2.x, l3.x))), high = max(max(l0.y, l1.y), max(l2.y, l3.y));
    bool right = (lane & 4) != 0;
    uint2 allSlices = WaveActiveBitOr(uint2(right ? 0 : slices, right ? slices : 0));
    uint2 allLow = WaveActiveMin(uint2(right ? 0xffffu : low, right ? low : 0xffffu));
    uint2 allHigh = WaveActiveMax(uint2(right ? 0 : high, right ? high : 0));
    if ((lane & 27) == 0)
    {
        uint2 quarter = uint2(x, y) >> 2;
        sliceOut[quarter] = asfloat(right ? allSlices.y : allSlices.x).xxxx;
        lowOut[quarter] = asfloat(right ? allLow.y : allLow.x).xxxx;
        highOut[quarter] = asfloat(right ? allHigh.y : allHigh.x).xxxx;
    }

    // the tile: each wave gives its half, the first thread writes
    classes = WaveActiveBitOr(classes);
    uint flags = (WaveActiveAnyTrue(any(lit)) ? 4 : 0) | (WaveActiveAnyTrue(any(glossy)) ? 2 : 0) | (WaveActiveAnyTrue(other) ? 1 : 0)
        | (WaveActiveAllTrue(all(lit | glossy)) ? 0 : 8);
    if (lane == 0) { H[t >> 4] = classes; H[(t >> 4) + 1] = flags; }
    GroupMemoryBarrierWithGroupSync();
    if (t != 0) return;
    classes = H[0] | H[2]; flags = H[1] | H[3];
    classesOut[gid.xy] = asfloat(classes).xxxx;
    stateOut[gid.xy] = asfloat((flags & 6) | ((flags & 8) ? (plain ? 8u : 1u) : 0u)).xxxx;

    bool small4 = c131[13].w != 0; uint before;
    counters.InterlockedAdd((passRows[5].y & 12u) + ((flags & 1) << 5), small4 ? 4u : 8u, before);
    uint tilesX = ((uint)screen.x + 15) >> 4, tilesY = ((uint)screen.y + 15) >> 4;
    uint place = (flags & 1) * tilesX * tilesY + (before >> (small4 ? 2 : 3));
    tileList[min(place, 134217727u)] = ((y << 17) | px).xxxx;
}
