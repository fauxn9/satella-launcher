// SPDX-License-Identifier: GPL-3.0-or-later

// f1eff11f31566a6e: one pass of a merge sort. Every pair of sorted runs becomes one sorted run of twice the length. An
// element is 8 bytes, a float key and a word; the order is the word's upper 12 bits, then the key, then the word.
//
// Written for Satella Launcher (2027-01-01).
//
// The title finds each element of the output by itself: a search for the k-th smallest of the two runs, one step of
// four dependent reads for each bit of the run's length, in each of the 64 threads. Here the group does it together:
// the 64 threads look for the place where the group's output begins, 64 probes at a time, read the next 64 elements of
// both runs once, and each thread finishes in group memory. The order is total, so there is one right answer and the
// output is the same to the byte.

cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[3]; };
cbuffer Pass : register(b2, space0) { uint4 pass[1]; };
static const ByteAddressBuffer countBuf = ResourceDescriptorHeap[inlineRows[0].x];
static const ByteAddressBuffer source = ResourceDescriptorHeap[inlineRows[0].w];
static const RWByteAddressBuffer target = ResourceDescriptorHeap[inlineRows[1].z];

static const uint N = 64u;
static const uint ROUNDS = 3u;                  // 65^3 elements a run

groupshared uint g_before[ROUNDS];              // probes that stay before the place looked for
groupshared uint g_key[2u * N];                 // the next 64 elements of the first run, then of the second
groupshared uint g_word[2u * N];

uint2 element(uint i) { return source.Load2(inlineRows[1].x + i * 8u); }

bool less(uint2 a, uint2 b)
{
    precise float x = asfloat(a.x), y = asfloat(b.x);
    bool apart = or(x < y, x > y);
    bool byKey = and((a.y ^ b.y) < 0x100000u, apart);
    return select(byKey, x < y, a.y < b.y);
}

void put(uint i, uint2 v) { target.Store2(i * 8u + (inlineRows[1].w & 12u), v); }

// How many elements of the first run are among the first d of the output: one thread alone.
uint split(uint first, uint firstLength, uint second, uint secondLength, uint d)
{
    uint lo = d - min(d, secondLength), hi = min(d, firstLength);
    [loop]
    while (lo < hi)
    {
        uint mid = (lo + hi) >> 1u;
        if (less(element(second + d - 1u - mid), element(first + mid))) hi = mid;
        else lo = mid + 1u;
    }
    return lo;
}

[numthreads(64, 1, 1)]
void main(uint3 gid : SV_GroupID, uint t : SV_GroupIndex)
{
    uint start = (gid.x + inlineRows[2].y) * N, i = start + t;
    uint count = countBuf.Load(inlineRows[0].y);
    if (start >= count) return;
    uint run = pass[0].x, pair = 2u * run;
    bool together = and((pair & (pair - 1u)) == 0u, and(pair >= N, run <= 262144u));

    // The pair of runs. The title's own arithmetic, in floats, for the lengths that are not powers of two.
    uint at = together ? start : i;
    float inverse = 1.0f / (float)pair;
    precise float place = floor((float)at * inverse) * (float)pair;
    uint first = together ? start & ~(pair - 1u) : (uint)place, second = first + run;
    uint firstLength = min(run, (uint)max(0, (int)(count - first)));
    uint secondLength = min(run, (uint)max(0, (int)(count - second)));
    uint k = together ? start & (pair - 1u) : i % pair;

    if (!together)
    {
        if (i >= count) return;
        uint2 v = uint2(0x7f800000u, 0xffffffffu);
        if (k < firstLength + secondLength)
        {
            uint a = split(first, firstLength, second, secondLength, k), b = k - a;
            uint2 x = element(first + min(a, run - 1u)), y = element(second + min(b, run - 1u));
            bool fromFirst = or(b >= secondLength, and(a < firstLength, !less(y, x)));
            v = select(fromFirst, x, y);
        }
        put(i, v);
        return;
    }

    if (t < ROUNDS) g_before[t] = 0u;
    GroupMemoryBarrierWithGroupSync();
    uint lo = k - min(k, secondLength), hi = min(k, firstLength);
    [unroll]
    for (uint r = 0u; r < ROUNDS; r++)
    {
        // The probes lie `step` apart; the ones whose element of the first run still comes out before the group are
        // the first ones, so their number says between which two the place is.
        uint step = (hi - lo + N) / (N + 1u), probe = lo + (t + 1u) * step - 1u;
        if (and(step != 0u, probe < hi))
        {
            if (!less(element(second + k - 1u - probe), element(first + probe))) InterlockedAdd(g_before[r], 1u);
        }
        GroupMemoryBarrierWithGroupSync();
        if (step != 0u)
        {
            uint before = g_before[r];
            hi = min(hi, lo + (before + 1u) * step - 1u);
            lo = lo + before * step;
        }
    }

    uint a0 = lo, b0 = k - lo;
    uint aCount = min(N, firstLength - a0), bCount = min(N, secondLength - b0);
    if (t < aCount) { uint2 v = element(first + a0 + t); g_key[t] = v.x; g_word[t] = v.y; }
    if (t < bCount) { uint2 v = element(second + b0 + t); g_key[N + t] = v.x; g_word[N + t] = v.y; }
    GroupMemoryBarrierWithGroupSync();
    if (i >= count) return;

    uint low = t - min(t, bCount), high = min(t, aCount);
    [loop]
    while (low < high)
    {
        uint mid = (low + high) >> 1u, other = N + t - 1u - mid;
        if (less(uint2(g_key[other], g_word[other]), uint2(g_key[mid], g_word[mid]))) high = mid;
        else low = mid + 1u;
    }
    uint a = low, b = t - low;
    uint2 x = uint2(g_key[min(a, N - 1u)], g_word[min(a, N - 1u)]), y = uint2(g_key[N + min(b, N - 1u)], g_word[N + min(b, N - 1u)]);
    bool fromFirst = or(b >= bCount, and(a < aCount, !less(y, x)));
    put(i, select(fromFirst, x, y));
}
