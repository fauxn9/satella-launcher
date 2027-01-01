// SPDX-License-Identifier: GPL-3.0-or-later

// fd46520032208bed, BilateralGrid:CS_ComputeLuminanceBilateralGrid: the grid of the picture's luminances from which the
// exposure of each place is taken. One group per tile of 64x64 pixels, 32 steps of luminance along the depth of a
// volume; in each the pixels' weights (y) and their weights times the logarithm of their luminance (x, z, w).
//
// Written by hand for Bedrock (sanzaru-js). Changed on 2027-01-01 for Satella Launcher: the views, constants and
// samplers are those of our own translation.
//
// A pixel (x, y) is the picture at (pixel + 0.5) * c[15].xy, times a gradient of colours down the picture and another
// across it; where c[0].x is not zero mixed with a second picture; then times the exposure. The logarithm of its
// luminance falls between two steps: both get a share of it, kept as 16 + 16 bits of one word.
//
// What differs from the translation:
// - In group memory the same step of a wave's lanes lies in one line. The translation keeps a thread's steps together,
//   so lanes that hit the same step write 32 lines.
// - The gradients are worked out once a group, for its 64 columns and 64 rows, not for each pixel.
// - One loop for each case (one picture, two, two with the curve); the 8 pixels of a thread's row are read together.
// - The 64 parts of a step are added in the order of the threads, as in the title.

cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[3]; };
cbuffer Settings : register(b3, space0) { float4 c[16]; };
#define FIRST_GROUP inlineRows[2].y
static const ByteAddressBuffer exposureBuf = ResourceDescriptorHeap[inlineRows[0].x];
static const Texture2D<float4> settingsTex = ResourceDescriptorHeap[inlineRows[0].w];
static const Texture2D<float4> pictureTex = ResourceDescriptorHeap[inlineRows[1].x];
static const Texture2D<float4> secondTex = ResourceDescriptorHeap[inlineRows[1].y];
static const RWTexture3D<float4> grid = ResourceDescriptorHeap[inlineRows[1].z];
SamplerState linearClamp : register(s3, space0);

groupshared uint H[33 * 64];     // bin x 64 + thread: weight in bits 0-15, value in bits 16-31, both x 512
groupshared float rowG[5 * 64];  // per row of the tile: gradient (3), v, v - c1.y; then the first wave's sums
groupshared float colG[6 * 64];  // per column: gradient (3), u, (u - c1.x) * c3.z, (u - c1.x) * c3.x

static const float EPS = asfloat(0x322bcc77u); // 1e-8

struct Row { float3 g; float v, dy; };
struct Column { float3 g; float u, ax, dx; };
struct Range { float exposure, lowest, highest, logLowest, inverse; };

// A three-stop curve: stops a1 (low end), a2 (middle), a0 (high end), eased by e1 and e2.
float3 gradient(float x, float e1, float e2, float middle, float3 s0, float3 s1, float3 s2)
{
    float floorOf = c[14].x;
    precise float3 a0 = max(floorOf, s0), a1 = max(floorOf, s1), a2 = max(floorOf, s2);
    precise float3 sum = a0 + a1;
    precise float3 off = mad(sum, 0.5, -a2);
    precise float3 m = mad(middle, off, a2);
    precise float3 dl = m - a1, dh = a0 - m;
    precise float3 lo = mad(dl, e1, a1), hi = mad(dh, e2, m);
    precise float3 d = hi - lo;
    precise float3 r = mad(d, x, lo);
    return r;
}

Row makeRow(uint py, float3 t2)
{
    precise float y = 0.5 + (float)py;
    precise float v = c[15].y * y;
    precise float past = saturate(mad(c[15].y, y, -c[6].w));
    precise float e2 = saturate(saturate(c[8].x * past) - c[7].w);
    precise float e1 = saturate(c[5].w + saturate(c[8].y * v));
    precise float3 s0 = mad(c[9].x, t2.z, c[7].xyz), s1 = mad(c[8].z, t2.x, c[5].xyz), s2 = mad(c[8].w, t2.y, c[6].xyz);
    precise float dy = mad(c[15].y, y, -c[1].y);
    Row r;
    r.g = gradient(v, e1, e2, c[13].z, s0, s1, s2);
    r.v = v;
    r.dy = dy;
    return r;
}

Column makeColumn(uint px, float3 t3)
{
    precise float x = 0.5 + (float)px;
    precise float u = c[15].x * x;
    precise float past = saturate(mad(c[15].x, x, -c[11].x));
    precise float e2 = saturate(saturate(c[12].y * past) - c[12].x);
    precise float e1 = saturate(c[10].x + saturate(c[12].z * u));
    precise float3 s0 = mad(c[13].y, t3.z, c[11].yzw), s1 = mad(c[12].w, t3.x, c[9].yzw), s2 = mad(c[13].x, t3.y, c[10].yzw);
    precise float d = u - c[1].x;
    precise float ax = c[3].z * d, dx = c[3].x * d;
    Column r;
    r.g = gradient(u, e1, e2, c[13].w, s0, s1, s2);
    r.u = u;
    r.ax = ax;
    r.dx = dx;
    return r;
}

Row loadRow(uint y)
{
    Row r;
    r.g = float3(rowG[y], rowG[64 + y], rowG[128 + y]);
    r.v = rowG[192 + y];
    r.dy = rowG[256 + y];
    return r;
}

Column loadColumn(uint x)
{
    Column r;
    r.g = float3(colG[x], colG[64 + x], colG[128 + x]);
    r.u = colG[192 + x];
    r.ax = colG[256 + x];
    r.dx = colG[320 + x];
    return r;
}

// The pixel's bin, what it adds to that bin and to the next one.
uint3 share(Range q, Row R, Column C, float3 a, float3 b, const bool blend, const bool curve)
{
    precise float3 k = R.g * a;
    k = k * C.g;
    if (blend)
    {
        precise float v = 0.0;
        if (curve)
        {
            precise float p = c[1].w * mad(c[3].w, R.dy, C.ax);
            precise float s = c[1].z * mad(c[3].y, R.dy, C.dx);
            precise float d0 = mad(p, p, -c[4].x);
            precise float d1 = mad(s, s, d0);
            precise float d2 = c[4].w * d1;
            precise float d = max(0.0, d2);
            precise float power = select(1.0 > d, -10.0 * d, 10.0 * (d - 2.0));
            precise float e = exp2(power);
            precise float inner = 1.0 - e;
            precise float outer = select(0.0 < (d - 1.0), e, 0.0) + asfloat(0x3f7f8034u);
            v = select(1.0 > d, inner, outer);
            v = c[2].w * v;
        }
        precise float t = saturate(mad(saturate(v), c[0].y, c[0].x));
        precise float3 kb = b - k;
        k = mad(kb, t, k);
    }
    precise float3 e3 = q.exposure * k;
    precise float l0 = asfloat(0x3f372474u) * e3.y;
    precise float l1 = mad(asfloat(0x3e59999au), e3.x, l0);
    precise float l2 = mad(asfloat(0x3d93a92au), e3.z, l1);
    precise float lum = EPS + min(max(q.lowest, l2), q.highest);
    precise float above = log2(lum) - q.logLowest;
    precise float r = q.inverse * above;
    precise float p512 = 15872.0 * saturate(r);         // 512 x the position 31 r: a power of two, same rounding
    uint n = (uint)p512, bin = n >> 9;                  // the bin, and in the low 9 bits floor(512 f)
    precise float whole = asfloat(0x4b000000u | bin) - 8388608.0; // (float)bin, exact
    precise float f = p512 * (1.0 / 512.0) - whole;     // the fraction, exact
    precise float g = 1.0 - f;
    precise float r512 = 512.0 * r;
    precise float v0 = r512 * g, v1 = r512 * f, w0 = 512.0 * g;
    return uint3(bin, ((uint)v0 << 16) | (uint)w0, ((uint)v1 << 16) | (n & 511u));
}

void tile(uint3 gid, uint t, Range q, const bool blend, const bool curve)
{
    uint2 size = asuint(c[15].zw);
    uint n;
    Column C[8];
    bool inside[8];
    [unroll] for (n = 0; n < 8; n++)
    {
        uint x = (t & 7) + n * 8;
        C[n] = loadColumn(x);
        inside[n] = gid.x * 64 + x < size.x;
    }
    [loop] for (uint y = t >> 3; y < 64; y += 8)
    {
        if (gid.y * 64 + y >= size.y) break;
        Row R = loadRow(y);
        float3 a[8], b[8];
        [unroll] for (n = 0; n < 8; n++)
        {
            a[n] = pictureTex.SampleLevel(linearClamp, float2(C[n].u, R.v), 0).xyz;
            b[n] = 0;
        }
        if (blend)
        {
            [unroll] for (n = 0; n < 8; n++) b[n] = secondTex.SampleLevel(linearClamp, float2(C[n].u, R.v), 0).xyz;
        }
        [unroll] for (n = 0; n < 8; n++)
        {
            uint3 s = share(q, R, C[n], a[n], b[n], blend, curve);
            if (inside[n])
            {
                uint at = s.x * 64 + t, h0 = H[at], h1 = H[at + 64];
                H[at + 64] = h1 + s.z;
                H[at] = h0 + s.y;
            }
        }
    }
}

[numthreads(64, 1, 1)]
void main(uint3 gid : SV_GroupID, uint t : SV_GroupIndex)
{
    gid.x += FIRST_GROUP;
    uint i;
    [unroll] for (i = 0; i < 32; i++) H[i * 64 + t] = 0;

    float4 limits = settingsTex.Load(int3(4, 0, 0));
    Range q;
    q.exposure = asfloat(exposureBuf.Load(inlineRows[0].y));
    q.lowest = limits.y;
    q.highest = limits.z;
    precise float lowE = EPS + limits.y, highE = EPS + limits.z;
    precise float logLowest = log2(lowE), logHighest = log2(highE);
    precise float span = logHighest - logLowest;
    precise float inverse = 1.0 / max(EPS, span);
    q.logLowest = logLowest;
    q.inverse = inverse;

    Row R = makeRow(gid.y * 64 + t, settingsTex.Load(int3(2, 0, 0)).xyz);
    Column C = makeColumn(gid.x * 64 + t, settingsTex.Load(int3(3, 0, 0)).xyz);
    rowG[t] = R.g.x; rowG[64 + t] = R.g.y; rowG[128 + t] = R.g.z; rowG[192 + t] = R.v; rowG[256 + t] = R.dy;
    colG[t] = C.g.x; colG[64 + t] = C.g.y; colG[128 + t] = C.g.z; colG[192 + t] = C.u; colG[256 + t] = C.ax; colG[320 + t] = C.dx;
    GroupMemoryBarrierWithGroupSync();

    if (asuint(c[0].x) == 0) tile(gid, t, q, false, false);
    else if (asuint(c[2].w) == 0) tile(gid, t, q, true, false);
    else tile(gid, t, q, true, true);
    GroupMemoryBarrierWithGroupSync();

    // Bin z = t & 31: threads 0-31 add the parts of threads 0 to 31, threads 32-63 go on from there with the others.
    uint z = t & 31, total = 0;
    precise float part[32];
    [unroll] for (i = 0; i < 32; i++)
    {
        uint h = H[z * 64 + (t & 32) + i], weight = h & 0xffffu;
        precise float w = (1.0 / 512.0) * (float)weight, v = (1.0 / 512.0) * (float)(h >> 16);
        precise float wl = select(weight == 0, 0.0, w * logLowest);
        part[i] = mad(wl, inverse, v);
        total += weight;
    }
    precise float back = 1.0 / inverse;
    precise float sum = 0.0;
    if (t < 32)
    {
        [unroll] for (i = 0; i < 32; i++) sum = mad(part[i], back, sum);
        rowG[z] = sum;
        rowG[64 + z] = asfloat(total);
    }
    GroupMemoryBarrierWithGroupSync();
    if (t >= 32)
    {
        sum = rowG[z];
        total += asuint(rowG[64 + z]);
        [unroll] for (i = 0; i < 32; i++) sum = mad(part[i], back, sum);
        grid[uint3(gid.xy, z)] = float4(sum, (float)total * (1.0 / 512.0), sum, sum);
    }
}
