// SPDX-License-Identifier: GPL-3.0-or-later

// Which pieces of objects are drawn, by their triangles: one group a piece. Three of the title's programs from this one
// source: 9f017d9011377efa, 87bf9e3f2bf2f052 (WALLS, within a ball and up to some walls) and 0452fc2d2e2fc4c3
// (LAST_FRAME, which looks for the piece where the last frame's depth shows it).
//
// Written for Satella Launcher (2027-01-01).
//
// A piece is listed for its draw when, as its object asks (`tests`):
// - 2: one of its vertices is in view, and within the ball and the walls;
// - 4: the nearest of its vertices is not behind the farthest depth of the square it covers, read in a pyramid of depths
//   at the level where that square is at most 4x4 texels;
// - 1: one of its triangles faces us.
//
// What differs from the translation, which gives the same list:
// - It finds the square with a tree of seven barriers, and has fifteen in all. Here a wave finds its part by itself, and
//   the group meets three times: once to begin, once with the vertices, once with the answers.
// - Reads that do not wait for each other are issued together: seven rounds from the settings to a vertex, not twenty.
// - The sixteen texels are read by sixteen threads at once. The translation reads them all in every thread, four by four.

cbuffer PassCb : register(b2, space0) { uint4 passCb[1]; };
cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[3]; };
cbuffer PassWords : register(b5, space0) { uint4 passRows[1]; };

#define FRAME_VIEW inlineRows[0].x
#define FRAME_BIAS inlineRows[0].y
#define VIEW_VIEW inlineRows[0].w
#define VIEW_BIAS inlineRows[1].x
#define VIEW_LENGTH inlineRows[1].y
#define FAR_VIEW inlineRows[1].z
#define LIST_VIEW inlineRows[1].w
#define COUNT_VIEW passRows[0].x
#define COUNT_BIAS passRows[0].y
#define FIRST_GROUP inlineRows[2].y
#define LAST_SLOT 606782u
#define LAST_BYTE 2147418112u
#define LAST_ENTRY 134217727u
#define KIND_VIEW 995903u
#define SHIFT_VIEW 995904u

#define IN_VIEW 1u
#define FACES 2u
#define UNCOVERED 4u

groupshared float3 corners[128];  // x, y and w of each vertex on the screen, before the division
groupshared int least[2];         // the square and the nearest depth, as integers in the order of the floats
groupshared int most[3];
groupshared uint found;

// The same order as the floats; its own inverse.
int Ordered(int bits) { return bits ^ ((bits >> 31) & 0x7fffffff); }

float Product(float a, float b) { return a == 0.0 ? 0.0 : a * b; }
float3 Divided(float3 v, float w) { float per = 1.0 / w; return float3(Product(v.x, per), Product(v.y, per), Product(v.z, per)); }

float4 Through(float4 rows[4], float3 v) { return rows[3] + mad(rows[2], v.z, mad(rows[1], v.y, rows[0] * v.x)); }

// The objects, a view of bytes or one of constants.
struct Objects
{
    bool bytes;
    uint slot;
    uint shift;
};

struct Rows { uint4 row[4096]; };

uint4 Words(Objects objects, uint at)
{
    uint4 words;
    if (objects.bytes)
    {
        ByteAddressBuffer block = ResourceDescriptorHeap[objects.slot];
        words = block.Load4(min(at, LAST_BYTE) + objects.shift);
    }
    else
    {
        ConstantBuffer<Rows> block = ResourceDescriptorHeap[objects.slot];
        [unroll] for (uint i = 0; i < 4; ++i)
            words[i] = block.row[(at + 4 * i) >> 4][((at + 4 * i) >> 2) & 3];
    }
    return words;
}

float3 Unpacked(uint3 words, uint kind)
{
    bool none;
    float3 v;
    if (kind & 0x20000000)
    {
        v = asfloat(words);
        none = (words.x & words.y & words.z) == 0xffffffff;
    }
    else if (kind & 0x10000000)
    {
        v = mad(0.005865103, float3(words.x & 1023, (words.x >> 10) & 1023, (words.x >> 20) & 1023), -3.0);
        none = words.x == 0xffffffff;
    }
    else
    {
        v = mad(float3(3.576279e-07, 3.576279e-07, 9.155413e-05),
                float3(words.x >> 8, (words.x & 255) | ((words.y << 8) & 0xffff00), words.y >> 16), -3.0);
        none = (words.x & words.y) == 0xffffffff;
    }
    return select(none, 0.0, v);
}

#if WALLS
bool Within(ByteAddressBuffer view, float3 at)
{
    bool within = true;
    if (passCb[0].x & 0x10000000)
    {
        float4 ball = asfloat(view.Load4(VIEW_BIAS + 244));
        float3 to = at - ball.xyz;
        within = ball.w <= 0.0 || sqrt(mad(to.z, to.z, mad(to.x, to.x, to.y * to.y))) < abs(ball.w);
    }
    if (passCb[0].x & 0x8000000)
    {
        uint count = min(view.Load(VIEW_BIAS + 452), 4096);
        uint end = VIEW_LENGTH & ~3u;
        [loop] for (uint i = 0; i < count; i += 4)
        {
            float4 walls[4];
            uint j;
            [unroll] for (j = 0; j < 4; ++j)
                walls[j] = asfloat(view.Load4(VIEW_BIAS + min(((i + j) << 4) + 260, end)));
            [unroll] for (j = 0; j < 4; ++j)
                within = within && (i + j >= count || 0.0 <= mad(walls[j].x, at.x, mad(walls[j].y, at.y, mad(walls[j].z, at.z, walls[j].w))));
        }
    }
    return within;
}
#endif

// The texel a thread reads of the square, at most 4x4, and whether the square has it. No square at all hides nothing.
bool Texel(float2 low, float2 high, float2 screen, uint t, out int3 at)
{
    float2 size = exp2(floor(log2(screen * 0.5)));
    float2 first = floor(float2(Product(mad(low.x, 0.5, 0.5), size.x), Product(mad(high.y, -0.5, 0.5), size.y)));
    float2 last = ceil(float2(Product(mad(high.x, 0.5, 0.5), size.x), Product(mad(low.y, -0.5, 0.5), size.y)));
    float level = max(0.0, ceil(log2(max(last.x - first.x, last.y - first.y))) - 1.0);
    float finer = max(0.0, level - 1.0);
    float per = exp2(-finer);
    int2 from = int2(floor(per * first));
    int2 count = int2(ceil(per * last)) - from;
    if (any(count >= 5))
    {
        finer = level;
        per = exp2(-level);
        from = int2(floor(per * first));
        count = int2(ceil(per * last)) - from;
    }
    float2 middle = 0.5 + float2(from);
    float2 uv = float2(Product(middle.x, 1.0 / floor(per * size.x)), Product(middle.y, 1.0 / floor(per * size.y)));

    Texture2D<float4> far = ResourceDescriptorHeap[FAR_VIEW];
    uint mip = uint(round(finer));
    uint2 held;
    uint levels;
    far.GetDimensions(mip, held.x, held.y, levels);
    uint2 step = uint2(t & 3, t >> 2);
    at = int3(min(max(floor(mad(uv, float2(held), -0.5)) + float2(step), 0.0), float2(held) - 1.0), mip);
    return all(count > int2(step));
}

[numthreads(128, 1, 1)]
void main(uint3 gid : SV_GroupID, uint t : SV_GroupIndex)
{
    ByteAddressBuffer view = ResourceDescriptorHeap[VIEW_VIEW];
    ByteAddressBuffer frame = ResourceDescriptorHeap[FRAME_VIEW];
    ByteAddressBuffer kinds = ResourceDescriptorHeap[KIND_VIEW];
    ByteAddressBuffer shifts = ResourceDescriptorHeap[SHIFT_VIEW];
    uint i;

    if (t == 0)
    {
        found = 0;
        least[0] = least[1] = 0x7fffffff;
        most[0] = most[1] = most[2] = 0x80000000;
    }

    // The settings: where the objects, their places and the pieces begin, then the matrices.
    uint3 lists = view.Load3(VIEW_BIAS);
    float4 toView[4], toScreen[4];
    [unroll] for (i = 0; i < 4; ++i) toView[i] = asfloat(view.Load4(VIEW_BIAS + 12 + 16 * i));
    [unroll] for (i = 0; i < 4; ++i) toScreen[i] = asfloat(view.Load4(VIEW_BIAS + 76 + 16 * i));
#if LAST_FRAME
    float4 toLast[4];
    [unroll] for (i = 0; i < 4; ++i) toLast[i] = asfloat(view.Load4(VIEW_BIAS + 140 + 16 * i));
#endif
    float2 screen = asfloat(frame.Load2(FRAME_BIAS + 68));
    Objects objects;
    objects.slot = min(passCb[0].y & 0x7ffffff, LAST_SLOT);
    objects.bytes = (kinds.Load(objects.slot << 2) & 0x3fffffff) != 0;
    objects.shift = shifts.Load(objects.slot << 2);
    GroupMemoryBarrierWithGroupSync();

    // The piece: its object below, its number above.
    uint pieceAt = lists.z + ((gid.x + FIRST_GROUP) << 2);
    uint piece = Words(objects, pieceAt).x;
    // The object: its mesh and tests, its place, how its vertices are kept, its draw.
    uint objectAt = lists.x + (piece & 0xffff) * 24;
    uint4 object = Words(objects, objectAt), kept = Words(objects, objectAt + 12);
    uint tests = object.x >> 24, kind = kept.x;

    uint meshSlot = min(object.x & 0xffffff, LAST_SLOT);
    uint cloudSlot = min((kind & 0x3000000 ? passCb[0].z : passCb[0].w) & 0x7ffffff, LAST_SLOT);
    ByteAddressBuffer mesh = ResourceDescriptorHeap[meshSlot];
    ByteAddressBuffer cloud = ResourceDescriptorHeap[cloudSlot];
    uint meshShift = shifts.Load(meshSlot << 2), cloudShift = shifts.Load(cloudSlot << 2);
    uint placeAt = lists.y + (object.y & 0xffffff) * 48;
    float4 row = asfloat(Words(objects, placeAt + 16 * min(WaveGetLaneIndex(), 2)));
    float4 x = WaveReadLaneAt(row, 0), y = WaveReadLaneAt(row, 1), z = WaveReadLaneAt(row, 2);

    uint2 mine = mesh.Load2(((piece >> 16 << 4) | 12) + meshShift), whole = mesh.Load2(meshShift);
    uint facesAt = ((whole.x << 4) & 0x1ffff0) | 12;
    uint vertexAt = facesAt + (whole.y << 2) + ((((mine.x << 2) & 0x10000) | (mine.y & 0xffff)) << 1) + (t << 1);
    uint last = mine.x & 127, faces = ((mine.x >> 7) & 127) + 1, firstFace = ((mine.x << 1) & 0x10000) | (mine.y >> 16);
    bool facing = (tests & 1) != 0 && t < faces;

    uint face = 0;
    if (facing)
        face = mesh.Load(((firstFace + t) << 2) + facesAt + meshShift);
    if (t <= last)
    {
        uint two = mesh.Load(min(vertexAt & 0x7ffffffc, LAST_BYTE) + meshShift);
        uint vertex = vertexAt & 2 ? two >> 16 : two & 0xffff;
        uint size = kind & 0x20000000 ? 12 : (kind & 0x10000000 ? 4 : 8);
        float3 v = Unpacked(cloud.Load3(vertex * size + ((kind << 4) & 0xffffff0) + 32 + cloudShift), kind);

        float3 at = float3(x.w + mad(z.x, v.z, mad(y.x, v.y, x.x * v.x)),
                           y.w + mad(z.y, v.z, mad(y.y, v.y, x.y * v.x)),
                           z.w + mad(z.z, v.z, mad(y.z, v.y, x.z * v.x)));
        float4 seen = Through(toView, at);
        float4 shown = mad(toScreen[3], seen.w, mad(toScreen[2], seen.z, mad(toScreen[1], seen.y, toScreen[0] * seen.x)));
        float3 flat = Divided(shown.xyz, shown.w);
        corners[t] = shown.xyw;

        bool inView = !(tests & 2) || (0.0 < flat.z && abs(flat.y) < 1.0 && abs(flat.x) < 1.0);
#if WALLS
        inView = inView && Within(view, at);
#endif
        bool first = WaveIsFirstLane();
        if (WaveActiveAnyTrue(inView) && first)
            InterlockedOr(found, IN_VIEW);
        if (tests & 4)
        {
#if LAST_FRAME
            float4 before = Through(toLast, at);
            flat = Divided(before.xyz, before.w);
#endif
            float2 low = WaveActiveMin(flat.xy);
            float3 high = WaveActiveMax(flat);
            if (first)
            {
                InterlockedMin(least[0], Ordered(asint(low.x)));
                InterlockedMin(least[1], Ordered(asint(low.y)));
                InterlockedMax(most[0], Ordered(asint(high.x)));
                InterlockedMax(most[1], Ordered(asint(high.y)));
                InterlockedMax(most[2], Ordered(asint(high.z)));
            }
        }
    }
    GroupMemoryBarrierWithGroupSync();
    if (!(found & IN_VIEW))
        return;

    if ((tests & 4) && t < 16)
    {
        float nearest = asfloat(Ordered(most[2]));
        int3 texel;
        bool read = Texel(asfloat(int2(Ordered(least[0]), Ordered(least[1]))),
                          asfloat(int2(Ordered(most[0]), Ordered(most[1]))), screen, t, texel);
        Texture2D<float4> far = ResourceDescriptorHeap[FAR_VIEW];
        if (nearest >= 1.0 || (read && nearest >= far.Load(texel).x))
            InterlockedOr(found, UNCOVERED);
    }
    if (facing)
    {
        float3 a = corners[min(face & 127, last)], b = corners[min((face >> 7) & 127, last)], c = corners[min((face >> 14) & 127, last)];
        float turn = mad(mad(c.y, b.x, -(c.x * b.y)), a.z, -(mad(c.z, b.x, -(c.x * b.z)) * a.y));
        if (0.0 < mad(mad(c.z, b.y, -(c.y * b.z)), a.x, turn))
            InterlockedOr(found, FACES);
    }
    GroupMemoryBarrierWithGroupSync();

    uint asked = ((tests & 1) ? FACES : 0) | ((tests & 4) ? UNCOVERED : 0);
    if (t == 0 && (found & asked) == asked)
    {
        RWByteAddressBuffer counts = ResourceDescriptorHeap[COUNT_VIEW];
        RWBuffer<uint4> list = ResourceDescriptorHeap[LIST_VIEW];
        uint before;
        counts.InterlockedAdd(min(((kept.y >> 20) & 1023) * (passCb[0].x & 0x3ffffff), LAST_BYTE) + (COUNT_BIAS & 12), 1, before);
        list[min((kept.y & 0xfffff) + before, LAST_ENTRY)] = (piece >> 16).xxxx;
    }
}
