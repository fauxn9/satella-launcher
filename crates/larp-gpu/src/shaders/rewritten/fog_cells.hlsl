// SPDX-License-Identifier: GPL-3.0-or-later

// 7ddd1b511732d145: which of up to 64 volumes of fog touch each cell of a grid round the eye, as two words for each cell.
//
// Written by hand for Tequila (recompdev, GPL-3.0-or-later). Changed on 2027-01-01 for Satella Launcher: the views and constants are
// those of our own translation.
//
// The translation has each of a group's 64 cells load every volume and work out its box from eight corners again. Here lane n does that
// for volume n alone, once for the group, and says whether any cell of the group can touch it; the cells look at those volumes only.
// What a cell does then is the title's, step for step. The first look is wide enough for rounding.

cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[2]; };
#define FRAME_AT inlineRows[0].y
#define BOXES_AT inlineRows[1].x
static const ByteAddressBuffer frame = ResourceDescriptorHeap[inlineRows[0].x];
static const ByteAddressBuffer boxes = ResourceDescriptorHeap[inlineRows[0].w];
static const RWTexture3D<float4> found = ResourceDescriptorHeap[inlineRows[1].z];

static const float TINY = 1.1754944e-38f;

// A box: its three axes, each with half its length. A ball: the rows of its matrix and its bend.
groupshared float4 shape[256];
groupshared float4 middle[64];   // the centre, and 1 for a box
groupshared uint near[2];

float along(float3 a, float3 v) { return mad(a.z, v.z, mad(a.x, v.x, a.y * v.y)); }
float3 unit(float3 v) { return v * rsqrt(max(along(v, v), TINY)); }

// Volume n for the whole group, whose cells have their middles within 1.5 cells of "at". False: none of them touches it.
bool hold(uint n, float3 at, float cell)
{
    const uint entry = FRAME_AT + (n * 9u + 1443u) * 16u;
    const float3 centre = asfloat(frame.Load3(entry));
    const bool box = (frame.Load(entry + 28u) & 4u) != 0u;
    const float3 mid = at - centre;
    const float wide = abs(cell) * 1.5f;
    middle[n] = float4(centre, box ? 1.0f : 0.0f);
    bool keep = true;
    if (box) {
        const uint r = n * 136u + BOXES_AT;
        const float3 from = asfloat(boxes.Load3(r));
        const float3 row0 = asfloat(boxes.Load3(r + 16u));
        const float3 row1 = asfloat(boxes.Load3(r + 32u));
        const float4 x = asfloat(boxes.Load4(r + 48u));
        const float4 y = asfloat(boxes.Load4(r + 64u));
        const float4 z = asfloat(boxes.Load4(r + 80u));
        const float4 o = asfloat(boxes.Load4(r + 96u));
        const float3 t = float3(x.w, y.w, z.w);
        const float yp = o.y + 1.0f, ym = 1.0f - o.y, zp = o.z + 1.0f, zm = 1.0f - o.z, xp = o.x + 1.0f, xm = 1.0f - o.x;
        const float a = o.w + xp, b = xp - o.w, c = o.w + xm, d = xm - o.w;
        float3 corner[8];
        corner[0] = (t + mad(z.xyz, zm, mad(b, x.xyz, -(y.xyz * yp)))) - from;
        corner[1] = (t + mad(z.xyz, zp, mad(y.xyz, yp, x.xyz * a))) - from;
        corner[2] = (t + mad(z.xyz, zm, mad(-yp, y.xyz, -(x.xyz * b)))) - from;
        corner[3] = (t + mad(z.xyz, zp, mad(yp, y.xyz, -(x.xyz * a)))) - from;
        corner[4] = (t + mad(-zp, z.xyz, mad(y.xyz, ym, x.xyz * c))) - from;
        corner[5] = (t + mad(-zp, z.xyz, mad(ym, y.xyz, -(x.xyz * c)))) - from;
        corner[6] = (t + mad(-zm, z.xyz, mad(d, x.xyz, -(y.xyz * ym)))) - from;
        corner[7] = (t + mad(-zm, z.xyz, mad(-ym, y.xyz, -(x.xyz * d)))) - from;
        float3 axis[3];
        axis[0] = unit(row0);
        axis[1] = unit(row1);
        axis[2] = unit(float3(mad(axis[1].z, axis[0].y, -(axis[0].z * axis[1].y)),
                              mad(axis[1].x, axis[0].z, -(axis[0].x * axis[1].z)),
                              mad(axis[1].y, axis[0].x, -(axis[0].y * axis[1].x))));
        [unroll] for (uint k = 0u; k < 3u; ++k) {
            float p[8];
            [unroll] for (uint i = 0u; i < 8u; ++i) p[i] = along(axis[k], corner[i]);
            const float most = max(max(max(p[0], p[1]), max(p[3], p[2])), max(max(p[6], p[4]), max(p[5], p[7])));
            const float least = min(min(min(p[0], p[1]), min(p[3], p[2])), min(min(p[6], p[4]), min(p[5], p[7])));
            precise const float halfway = (k == 0u ? (cell + most) - least : (cell - least) + most) * 0.5f;
            shape[n * 4u + k] = float4(axis[k], halfway);
            if (abs(dot(axis[k], mid)) > halfway * 1.001f + dot(abs(axis[k]), abs(mid) * 0.001f + wide * 1.001f)) keep = false;
        }
    }
    else {
        const uint more = FRAME_AT + (n * 9u + 1448u) * 16u;
        const float4 x = asfloat(frame.Load4(more)), y = asfloat(frame.Load4(more + 16u));
        const float4 z = asfloat(frame.Load4(more + 32u)), s = asfloat(frame.Load4(more + 48u));
        shape[n * 4u] = x;
        shape[n * 4u + 1u] = y;
        shape[n * 4u + 2u] = z;
        shape[n * 4u + 3u] = s;
        // The three numbers whose squares ball() adds are below 1 in a cell it touches, and that bounds the rows. The one
        // along the bend is a root of a quadratic. With s.z above 1 it can be -1 / s.z wherever the cell is, and with a
        // small s.z that is not nought it is mostly rounding, so neither says anything.
        if (max(max(x.w, y.w), z.w) > 0.0f) {
            const bool steady = (s.z == 0.0f || abs(s.z) >= 1.e-04f) && abs(s.z) <= 0.9f && abs(s.y) <= 4.0f;
            const float3 most = float3(1.0f + abs(s.x) + abs(s.w), 1.0f + abs(s.y), 1.0f + abs(s.z));
            const float3x3 rows = float3x3(x.x, y.x, z.x, x.y, y.y, z.y, x.z, y.z, z.z);
            [unroll] for (uint k = 0u; k < 3u; ++k)
                if ((k != 1u || steady) && abs(dot(rows[k], mid)) > 1.05f * most[k] + dot(abs(rows[k]), abs(mid) * 0.001f + wide * 1.5f)) keep = false;
        }
    }
    return keep;
}

// Whether the point of the cell that is nearest to the centre lies in the ball, where its three fades are above nought.
// Not "precise": that spreads to all before it, and form 0 leaves the driver free to join those steps.
bool ball(uint n, float3 centre, float3 at, float reach)
{
    const float4 x = shape[n * 4u], y = shape[n * 4u + 1u], z = shape[n * 4u + 2u], s = shape[n * 4u + 3u];
    const float3 to = centre - at;
    const float square = along(to, to), turn = rsqrt(max(square, TINY));
    const float3 q = mad(turn * to, min(reach, sqrt(square)), at) - centre;
    const float a = mad(z.x, q.z, mad(y.x, q.y, x.x * q.x));
    const float b = mad(z.y, q.z, mad(y.y, q.y, x.y * q.x));
    const float c = mad(z.z, q.z, mad(y.z, q.y, x.z * q.x));
    const float e = mad(-s.z, b, mad(s.y, c, 1.0f));
    const float bend = (s.z < 0.0f || s.z > 0.0f) ? s.z : 1.e-04f;
    const float top = sqrt(mad(4.0f * b, bend, e * e)) - e;
    const float r0 = 1.0f / (bend + bend), t0 = top * r0;
    const float up = top == 0.0f ? 0.0f : t0;
    const float r1 = 1.0f / mad(up, s.z, 1.0f), t1 = c * r1;
    const float side = c == 0.0f ? 0.0f : t1;
    const float r2 = 1.0f / mad(s.x, side, mad(up, s.w, 1.0f)), t2 = a * r2;
    const float over = a == 0.0f ? 0.0f : t2;
    const float away = -sqrt(mad(over, over, mad(side, side, up * up)));
    return 0.0f < (saturate(mad(y.w, away, y.w)) * saturate(mad(x.w, away, x.w))) * saturate(mad(z.w, away, z.w));
}

[numthreads(4, 4, 4)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID, uint lane : SV_GroupIndex)
{
    const float3 grid = asfloat(frame.Load3(FRAME_AT + 23072u));   // cells along a side, its length, volumes
    precise const float one = 1.0f / grid.x, step = grid.y * one;
    const float cell = grid.y == 0.0f ? 0.0f : step;

    if (lane < 2u) near[lane] = 0u;
    GroupMemoryBarrierWithGroupSync();
    if (lane < uint(grid.z)) {
        const float3 heart = grid.y * mad(float3(group * 4u + 2u), one, -0.5f);
        if (hold(lane, heart, cell)) InterlockedOr(near[lane >> 5], 1u << (lane & 31u));
    }
    GroupMemoryBarrierWithGroupSync();

    const uint3 to = group * 4u + local;
    const float3 at = grid.y * mad(0.5f + float3(to), one, -0.5f);
    uint bits[2];
    [unroll] for (uint w = 0u; w < 2u; ++w) {
        bits[w] = 0u;
        for (uint left = near[w]; left != 0u; left &= left - 1u) {
            const uint bit = firstbitlow(left), n = bit + w * 32u;
            const float4 centre = middle[n];
            bool touched;
            if (centre.w != 0.0f) {
                const float4 a = shape[n * 4u], b = shape[n * 4u + 1u], c = shape[n * 4u + 2u];
                const float3 d = at - centre.xyz;
                touched = abs(along(a.xyz, d)) <= a.w && abs(along(b.xyz, d)) <= b.w && abs(along(c.xyz, d)) <= c.w;
            }
            else
                touched = ball(n, centre.xyz, at, cell * 0.5f);
            if (touched) bits[w] |= 1u << bit;
        }
    }
    found[uint3(to.xy, to.z * 2u)] = asfloat(bits[0]);
    found[uint3(to.xy, to.z * 2u + 1u)] = asfloat(bits[1]);
}
