// AMD's optical flow of FSR 3.1 frame generation finds each 8x8 block of the picture in
// the previous one: 16x16 places, the sum of absolute differences at each. This is that
// pass (`ffx_opticalflow_compute_optical_flow_advanced_pass_v5`) written again for a card
// whose waves are 32 threads: the same vectors to the bit, in about two thirds of the
// time on Turing.
//
// - A wave has one block to itself and its threads eight places each (AMD: the group's
//   64 threads share a block, four places each), so a row read serves two rows of
//   places, and nothing is passed between waves.
// - A byte is put in the low bits of the float 2^23: that float, the difference of two
//   and the sum of 64 are all exact, and floats leave the integer units to the unpacking.
//
// Bindings and constants are AMD's; `swap.rs` puts it on AMD's root signature.
// (Local addition, not of LarpMoreBetter's releases.)

cbuffer cbOF : register(b0)
{
    int2 input_size;
    uint level;
    uint levels;
    uint frame_index;
    uint transfer_function;
    float2 luminance;
};
Texture2D<uint> current_luma : register(t0);
Texture2D<uint> previous_luma : register(t1);
RWTexture2D<int2> flow : register(u0);
RWTexture2D<uint> scene_change : register(u1);

// The group's 16x16 pixels, four to a word.
groupshared uint pixels[64];
// Each wave's 24 rows of 24 pixels of the previous picture.
groupshared uint window[2 * 144];

// Four pixels in a row from `at`, the picture's edge repeated outside it.
uint four(Texture2D<uint> luma, int2 at, int2 size)
{
    const int x = max(0, min(size.x - 4, at.x)), y = max(0, min(size.y - 1, at.y));
    uint v = luma.Load(int3(x, y, 0)) | luma.Load(int3(x + 1, y, 0)) << 8 | luma.Load(int3(x + 2, y, 0)) << 16
        | luma.Load(int3(x + 3, y, 0)) << 24;
    if (at.x < 0)
    {
        const uint edge = v & 0xff;
        v = v << 8 | edge;
        if (at.x < -1) v = v << 8 | edge;
        if (at.x < -2) v = v << 8 | edge;
    }
    else if (at.x > size.x - 4)
    {
        const uint edge = v & 0xff000000;
        v = v >> 8 | edge;
        if (at.x >= size.x - 2) v = v >> 8 | edge;
        if (at.x >= size.x - 1) v = v >> 8 | edge;
    }
    return v;
}

uint apart(uint a, uint b)
{
    return abs(int(a & 0xff) - int(b & 0xff)) + abs(int(a >> 8 & 0xff) - int(b >> 8 & 0xff))
        + abs(int(a >> 16 & 0xff) - int(b >> 16 & 0xff)) + abs(int(a >> 24) - int(b >> 24));
}

float exact(uint four_pixels, uint shift)
{
    return asfloat((four_pixels >> shift & 0xff) | 0x4b000000);
}

struct Row
{
    float v[11];
};

Row window_row(uint word)
{
    const uint a = window[word], b = window[word + 1], c = window[word + 2];
    Row row;
    row.v[0] = exact(a, 0);
    row.v[1] = exact(a, 8);
    row.v[2] = exact(a, 16);
    row.v[3] = exact(a, 24);
    row.v[4] = exact(b, 0);
    row.v[5] = exact(b, 8);
    row.v[6] = exact(b, 16);
    row.v[7] = exact(b, 24);
    row.v[8] = exact(c, 0);
    row.v[9] = exact(c, 8);
    row.v[10] = exact(c, 16);
    return row;
}

// A row of the block against a row of the window at four places side by side.
void add(inout float4 sums, Row there, float here[8])
{
    [unroll] for (uint k = 0; k < 8; k++)
    {
        sums.x += abs(there.v[k] - here[k]);
        sums.y += abs(there.v[k + 1] - here[k]);
        sums.z += abs(there.v[k + 2] - here[k]);
        sums.w += abs(there.v[k + 3] - here[k]);
    }
}

[numthreads(64, 1, 1)]
void main(int3 group : SV_GroupID, uint thread : SV_GroupIndex)
{
    const uint column = thread & 3, down = thread >> 2;
    const int2 at = int2(column << 2 | group.x << 4, down | group.y << 4);
    if (frame_index < 6 || (scene_change[uint2(1, 0)] & 15) != 0)
    {
        if (((down & 7) | (thread & 1)) == 0) flow[at >> 3] = 0;
        return;
    }
    // The coarsest level starts from no motion, the others from the level before.
    const bool predicted = level != levels - 1;
    const int2 size = input_size >> level;
    const uint wave = thread >> 5, lane = thread & 31;
    const uint four_here = four(current_luma, at, size);
    pixels[thread] = four_here;
    // A wave's lines are its two blocks': the difference where nothing moved, one block
    // in each half of the word (16,320 at most).
    const uint still = WaveActiveSum(apart(four_here, four(previous_luma, at, size)) << (column >> 1) * 16);
    [loop] for (uint side = 0; side < 2; side++)
    {
        const int2 of = int2(side, wave), to = group.xy * 2 + of;
        const int2 start = (predicted ? flow[to] : 0) - 8;
        const uint base = wave * 144;
        if (side != 0) GroupMemoryBarrierWithGroupSync();
        for (uint word = lane; word < 144; word += 32)
        {
            window[base + word] = four(previous_luma, start + (group.xy * 2 + of) * 8 + int2(word % 6 * 4, word / 6), size);
        }
        GroupMemoryBarrierWithGroupSync();
        const uint y = lane >> 2 << 1;
        const uint first = base + y * 6 + column, corner = side * 2 + wave * 32;
        float4 upper = 0, lower = 0;
        Row row = window_row(first);
        // Four rows a turn: all eight written out no longer fit the card's instruction cache.
        [loop] for (uint half = 0; half < 8; half += 4)
        {
            [unroll] for (uint quarter = 0; quarter < 4; quarter++)
            {
                const uint n = half + quarter;
                const uint p = pixels[corner + n * 4], q = pixels[corner + n * 4 + 1];
                const float here[8] = { exact(p, 0), exact(p, 8), exact(p, 16), exact(p, 24), exact(q, 0), exact(q, 8), exact(q, 16), exact(q, 24) };
                const Row next = window_row(first + (n + 1) * 6);
                add(upper, row, here);
                add(lower, next, here);
                row = next;
            }
        }
        // The least sum; of equal ones the nearest to the start, by row, then by column.
        const uint4 x = uint4(0, 1, 2, 3) + (column << 2);
        const uint4 beside = uint4(abs(int4(x) - 8)) << 8 | x;
        const uint4 a = uint4(upper) << 16 | uint(abs(int(y) - 8)) << 12 | y << 4 | beside;
        const uint4 b = uint4(lower) << 16 | uint(abs(int(y) - 7)) << 12 | (y + 1) << 4 | beside;
        const uint4 least = min(a, b);
        const uint best = WaveActiveMin(min(min(least.x, least.y), min(least.z, least.w)));
        int2 found = start + int2(best & 15, best >> 4 & 15);
        if (level == 0 && (still >> side * 16 & 0xffff) <= best >> 16) found = 0;
        if (lane == 0) flow[to] = found;
    }
}
