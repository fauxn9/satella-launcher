// SPDX-License-Identifier: GPL-3.0-or-later

// The waves of the sea: from the heights of its 256 x 256 waves to those of its surface, and to how far each point of it
// moves aside. An inverse Fourier transform, one group a line: ddff4833d895caf0 moves the waves to the picture's time
// and transforms the rows, 811d22a5c9d794db (COLUMNS) then transforms the columns and keeps the real part.
//
// Written for Satella Launcher (2027-01-01).
//
// The translation halves the line eight times over, in 256 threads that meet before each half and find a sine and a
// cosine each time. Here 16 threads take 16 points each, twice: they meet once. The results differ by the rounding of
// their last digits, and there are fewer roundings here.

cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[3]; };

#if COLUMNS
#define HEIGHT_FROM inlineRows[0].x
#define SIDE_FROM inlineRows[0].y
#define HEIGHT_TO inlineRows[0].z
#define SIDE_TO inlineRows[0].w
#else
cbuffer FrameCb : register(b0, space0) { uint4 settings[4]; };
#define WAVES_FROM inlineRows[0].x
#define SIDE_TO inlineRows[0].y
#define HEIGHT_TO inlineRows[0].z
#endif

static const float TURN = 6.28318530718;

// Three complex numbers: both moves aside and the height.
struct Point
{
    float3 re;
    float3 im;
};

groupshared float4 sides[256];
groupshared float2 heights[256];

Point Sum(Point a, Point b) { a.re += b.re; a.im += b.im; return a; }
Point Less(Point a, Point b) { a.re -= b.re; a.im -= b.im; return a; }

// `a` turned by `part` of a whole turn.
Point Turned(Point a, float part)
{
    float s, c;
    sincos(TURN * part, s, c);
    Point b;
    b.re = a.re * c - a.im * s;
    b.im = a.re * s + a.im * c;
    return b;
}

void Four(inout Point a, inout Point b, inout Point c, inout Point d)
{
    Point even = Sum(a, c), other = Less(a, c), odd = Sum(b, d), last = Less(b, d), quarter;
    quarter.re = -last.im;
    quarter.im = last.re;
    a = Sum(even, odd);
    b = Sum(other, quarter);
    c = Less(even, odd);
    d = Less(other, quarter);
}

void Sixteen(inout Point p[16])
{
    uint i, j;
    [unroll] for (i = 0; i < 4; ++i)
    {
        Four(p[i], p[i + 4], p[i + 8], p[i + 12]);
        [unroll] for (j = 1; j < 4; ++j)
            if (i != 0)
                p[i + 4 * j] = Turned(p[i + 4 * j], float(i * j) / 16.0);
    }
    [unroll] for (i = 0; i < 4; ++i)
        Four(p[4 * i], p[4 * i + 1], p[4 * i + 2], p[4 * i + 3]);
    Point q[16] = p;
    [unroll] for (i = 0; i < 16; ++i)
        p[i] = q[(i >> 2) + 4 * (i & 3)];
}

#if COLUMNS
Point Given(uint along, uint at)
{
    Texture2D<float4> side = ResourceDescriptorHeap[SIDE_FROM];
    Texture2D<float4> height = ResourceDescriptorHeap[HEIGHT_FROM];
    float4 a = side.Load(int3(along, at, 0));
    float2 b = height.Load(int3(along, at, 0)).xy;
    Point p;
    p.re = float3(a.xy, b.x);
    p.im = float3(a.zw, b.y);
    return p;
}

void Give(uint along, uint at, Point p)
{
    RWTexture2D<float4> side = ResourceDescriptorHeap[SIDE_TO];
    RWTexture2D<float4> height = ResourceDescriptorHeap[HEIGHT_TO];
    float3 v = (along + at) & 1 ? -p.re : p.re;
    side[uint2(along, at)] = v.xyxx;
    height[uint2(along, at)] = v.zzzz;
}
#else
// What row `of` of the settings says for this sea, one of three.
float Ours(uint of)
{
    uint4 row = settings[of];
    return asfloat(settings[0].y == 2 ? row.z : (settings[0].y == 1 ? row.y : row.x));
}

// The waves `at` of the row: the two that meet there, moved to the time of the picture.
Point Given(uint along, uint at)
{
    Texture2D<float4> waves = ResourceDescriptorHeap[WAVES_FROM];
    float2 way = Ours(1) * (float2(at, along) - 128.0);
    float2 a = waves.Load(int3(at, along, 0)).xy;
    float2 b = waves.Load(int3(256 - at, 256 - along, 0)).xy;
    float size = max(1e-06, sqrt(mad(way.x, way.x, way.y * way.y)));
    float turn = (0.001 * asfloat(settings[0].x)) * sqrt(9.81 * size);
    float s, c;
    turn = mad(turn, 0.15915494309, -trunc(0.15915494309 * turn));
    sincos(TURN * (turn - round(turn)), s, c);
    float2 now = float2((a.x + b.x) * c - (a.y + b.y) * s, (a.x - b.x) * s + (a.y - b.y) * c) * Ours(2);
    float2 aside = Ours(3) * float2(-now.y, now.x) / size;
    Point p;
    p.re = float3(aside.x * way, now.x);
    p.im = float3(aside.y * way, now.y);
    return p;
}

void Give(uint along, uint at, Point p)
{
    RWTexture2D<float4> side = ResourceDescriptorHeap[SIDE_TO];
    RWTexture2D<float4> height = ResourceDescriptorHeap[HEIGHT_TO];
    side[uint2(at, along)] = float4(p.re.xy, p.im.xy);
    height[uint2(at, along)] = float4(p.re.z, p.im.z, p.re.zz);
}
#endif

[numthreads(16, 1, 1)]
void main(uint3 gid : SV_GroupID, uint t : SV_GroupIndex)
{
#if COLUMNS
    uint along = gid.x, first = gid.y << 8;
#else
    uint along = gid.y, first = gid.x << 8;
#endif
    Point p[16];
    uint i;
    [unroll] for (i = 0; i < 16; ++i)
        p[i] = Given(along, first + 16 * i + t);
    Sixteen(p);
    [unroll] for (i = 0; i < 16; ++i)
    {
        Point turned = Turned(p[i], float(t * i) / 256.0);
        sides[16 * i + t] = float4(turned.re.xy, turned.im.xy);
        heights[16 * i + t] = float2(turned.re.z, turned.im.z);
    }
    GroupMemoryBarrierWithGroupSync();

    [unroll] for (i = 0; i < 16; ++i)
    {
        float4 side = sides[16 * t + i];
        float2 height = heights[16 * t + i];
        p[i].re = float3(side.xy, height.x);
        p[i].im = float3(side.zw, height.y);
    }
    Sixteen(p);
    [unroll] for (i = 0; i < 16; ++i)
        Give(along, first + 16 * i + t, p[i]);
}
