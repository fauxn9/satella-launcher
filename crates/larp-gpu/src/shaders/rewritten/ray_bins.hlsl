// SPDX-License-Identifier: GPL-3.0-or-later

// CS_GenerateRayBinOffsets, the body of two of the title's programs: 2809db6c31de483d (LEFT_OVER 0), for the rays of a
// whole pass, and 9d1d228b02e56a96 (LEFT_OVER 1), for those left of one. They differ in where the numbers lie.
//
// Written by hand by recompdev for Tequila (89c9817), reached here by way of Bedrock (sanzaru-js). Changed on
// 2027-01-01 for Satella Launcher: the views and constants are those of our own translations.
//
// The rays of a pass are sorted by tile and, in a tile, into 8 classes: a bin is tile * 8 + class. From the number of
// rays of each bin:
// - the rays of the tile's bins before it;
// - the list of chunks of up to 32 rays that the traced pass takes one group each from: a chunk holds the place of its
//   first ray, and the last one of a bin also the rays in it, in its upper 5 bits;
// - the number of chunks, added to a counter, which is also where a group's chunks begin in the list.
//
// What differs from the translation: the console does 64 tiles a group, one a lane, and each lane writes its bin's
// chunks one after the other, for as many rounds as the fullest bin has chunks. Here a group has 1024 threads and
// shares its chunks out among all of them. The values and their places are the same; the counter is added to once a
// group and not once a class, so where a dispatch has two groups their chunks lie in two pieces and not in sixteen
// mixed ones, whose order was never fixed.

cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[3]; };
#if LEFT_OVER
cbuffer Pass : register(b2, space0) { uint4 pass[1]; };
cbuffer Settings : register(b7, space0) { uint4 settings[12]; };
#define COUNTER_BIAS inlineRows[1].y
#else
cbuffer Settings : register(b3, space0) { uint4 settings[32]; };
#define COUNTER_BIAS inlineRows[0].w
#endif

static const uint LOOP_GUARD = 65536u;  // chunks a thread: 67 million a group, no count of the title comes near
static const uint MAX_ELEMENT = 134217727u;

static const uint THREADS = 1024u;
static const uint GROUP_TILES = 64u;
static const uint CLASSES = 8u;
static const uint BINS = GROUP_TILES * CLASSES;
static const uint BLOCK = 32u;

// The bins in the order of their chunks: class * 64 + the tile's place in the group.
groupshared uint g_rays[BINS];        // the rays of the bin
groupshared uint g_place[BINS];       // the place of its first ray
groupshared uint g_start[BINS + 1u];  // its first chunk, counted from the group's first; the last: all chunks
groupshared uint g_sum[BINS / BLOCK]; // the chunks of 32 bins
groupshared uint g_base;              // the group's first chunk in the list

void bin_offsets(uint group, uint t, uint tiles, uint tile_rays, uint rays_slot, uint before_slot, uint chunks_slot,
                 uint counter_slot)
{
    uint first_tile = group * GROUP_TILES;
    if (first_tile >= tiles)
        return;

    if (t < GROUP_TILES)
    {
        Buffer<uint> rays = ResourceDescriptorHeap[rays_slot];
        RWBuffer<uint4> before = ResourceDescriptorHeap[before_slot];
        uint tile = first_tile + t;
        bool live = tile < tiles;
        uint n[CLASSES];
        uint c;
        [unroll]
        for (c = 0u; c < CLASSES; ++c)
            n[c] = live ? rays[min(tile * CLASSES + c, MAX_ELEMENT)] : 0u;
        uint sum = 0u;
        [unroll]
        for (c = 0u; c < CLASSES; ++c)
        {
            if (live)
                before[min(tile * CLASSES + c, MAX_ELEMENT)] = sum.xxxx;
            g_rays[c * GROUP_TILES + t] = n[c];
            g_place[c * GROUP_TILES + t] = tile * tile_rays + sum;
            sum += n[c];
        }
    }
    GroupMemoryBarrierWithGroupSync();

    if (t < BINS / BLOCK)
    {
        uint sum = 0u;
        [unroll]
        for (uint i = 0u; i < BLOCK; ++i)
        {
            g_start[t * BLOCK + i] = sum;
            sum += (g_rays[t * BLOCK + i] + 31u) >> 5u;
        }
        g_sum[t] = sum;
    }
    GroupMemoryBarrierWithGroupSync();

    if (t <= BINS)
    {
        uint sum = 0u;
        for (uint b = 0u; b < t / BLOCK; ++b)
            sum += g_sum[b];
        if (t < BINS)
        {
            g_start[t] += sum;
        }
        else
        {
            uint base = 0u;
            if (sum != 0u)
            {
                RWByteAddressBuffer counter = ResourceDescriptorHeap[counter_slot];
                counter.InterlockedAdd(COUNTER_BIAS & 12u, sum, base);
            }
            g_start[BINS] = sum;
            g_base = base;
        }
    }
    GroupMemoryBarrierWithGroupSync();

    // Each thread writes a run of chunks that follow each other. The guard, and the bound on the bin below, are for
    // counts that make no sense, as the guard of the translation's loops.
    uint all = g_start[BINS];
    uint run = min((all + THREADS - 1u) / THREADS, LOOP_GUARD);
    uint i = t * run;
    uint end = min(i + run, all);
    if (i >= end)
        return;
    // The last bin that begins at or before the first of them: bins without rays begin where the next one does.
    uint bin = 0u;
    [unroll]
    for (uint s = BINS / 2u; s != 0u; s >>= 1u)
        if (g_start[bin + s] <= i)
            bin += s;
    uint start = g_start[bin];
    uint next = g_start[bin + 1u];
    uint place = g_place[bin];
    uint rays = g_rays[bin];
    uint base = g_base;
    RWBuffer<uint4> chunks = ResourceDescriptorHeap[chunks_slot];
    [loop]
    for (; i < end; ++i)
    {
        [loop]
        while (i >= next && bin < BINS - 1u)
        {
            ++bin;
            start = next;
            next = g_start[bin + 1u];
            place = g_place[bin];
            rays = g_rays[bin];
        }
        uint v = ((i - start) * 32u + place) & 0x7ffffffu;
        if (i + 1u == next)
            v |= rays << 27u;
        chunks[min(base + i, MAX_ELEMENT)] = v.xxxx;
    }
}

[numthreads(1024, 1, 1)]
void main(uint3 gid : SV_GroupID, uint t : SV_GroupIndex)
{
    uint group = gid.x + inlineRows[2].y;
#if LEFT_OVER
    // The constants' own view: the tiles of pass `pass[0].x`, which lie past the reach of the bank. Zero past its end.
    ByteAddressBuffer constants = ResourceDescriptorHeap[inlineRows[0].x];
    uint at = ((pass[0].x + 49u) << 4u) | 8u;
    uint tiles = at + 4u <= inlineRows[0].z ? constants.Load(inlineRows[0].y + at) : 0u;
    uint side = settings[11].y;
    bin_offsets(group, t, tiles, side * side, inlineRows[0].w, inlineRows[1].z, inlineRows[1].w, inlineRows[1].x);
#else
    bin_offsets(group, t, settings[9].x * settings[9].y, settings[31].y << 15u, inlineRows[0].x, inlineRows[1].x,
                inlineRows[0].y, inlineRows[0].z);
#endif
}
