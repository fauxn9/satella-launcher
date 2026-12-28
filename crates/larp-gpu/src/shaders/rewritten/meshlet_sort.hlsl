// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// The title's sorts of the pieces of objects (what is seen, what is hidden behind the last frame's depth), written by
// hand for the native root signature: 3b471c122be79b3e with WALLS=0, 764ca63daec9c616 with WALLS=1. The body is the
// Coroq contributors'; the registers, the clamps and the shifts are those of our own translations of the two programs.

cbuffer PassCb : register(b2, space0) { uint4 passCb[16]; };
cbuffer InlineWords : register(b4, space0) { uint4 inlineRows[3]; };
cbuffer PassWords : register(b5, space0) { uint4 passRows[1]; };

#define FRAME_VIEW inlineRows[0].x
#define FRAME_BIAS inlineRows[0].y
#define VIEW_VIEW inlineRows[0].w
#define VIEW_BIAS inlineRows[1].x
#define FAR_VIEW inlineRows[1].z
#define LIST_VIEW inlineRows[1].w
#define COUNT_VIEW passRows[0].x
#define COUNT_BIAS passRows[0].y
#define FIRST_GROUP inlineRows[2].y
#define LAST_SLOT 606782u
#define LAST_BYTE 2147418112u
#define LAST_ENTRY 134217727u
#define SHIFT_VIEW 995904u
#define TILE 32.0
#define PER_AXIS 0.0317460299
#define PER_STEP 0.000488400517

// A block of memory named by its place in the heap. Both kinds the programs read this way (the objects, their pieces) are
// raw views: the translation reads part of each as bytes whatever the view is.
struct Block
{
    ByteAddressBuffer bytes;
    uint shift;
    uint Load(uint at) { return bytes.Load(min(at, LAST_BYTE) + shift); }
    uint2 Load2(uint at) { return bytes.Load2(min(at, LAST_BYTE) + shift); }
    uint4 Load4(uint at) { return bytes.Load4(min(at, LAST_BYTE) + shift); }
};

Block Opened(uint slot)
{
    ByteAddressBuffer shifts = ResourceDescriptorHeap[SHIFT_VIEW];
    Block block;
    slot = min(slot, LAST_SLOT);
    block.bytes = ResourceDescriptorHeap[slot];
    block.shift = shifts.Load(slot << 2);
    return block;
}

struct Place
{
    float3 x;
    float3 y;
    float3 z;
    float3 at;
};

struct Piece
{
    float3 middle;
    float reach;
    float3 way;
    float spread;
    bool faces;
};

struct Square
{
    int2 from;
    int2 count;
    int finer;
    float per;
    float2 size;
};

float3 Turned(Place place, float3 v) { return mad(v.z, place.z, mad(v.y, place.y, v.x * place.x)); }

Place PlaceAt(Block block, uint at)
{
    float4 a = asfloat(block.Load4(at));
    float4 b = asfloat(block.Load4(at + 16));
    float4 c = asfloat(block.Load4(at + 32));
    Place place;
    place.x = a.xyz;
    place.y = b.xyz;
    place.z = c.xyz;
    place.at = float3(a.w, b.w, c.w);
    return place;
}

float2 Tile(uint packed) { return float2(int(packed << 16) >> 16, int(packed) >> 16); }

float3 FromCamera(float3 at, float4 camera)
{
    float2 tile = trunc(at.xy / TILE);
    return float3(mad(TILE, tile - Tile(asuint(camera.w)), mad(-TILE, tile, at.xy - camera.xy)), at.z - camera.z);
}

float Squared(float3 v) { return mad(v.z, v.z, mad(v.y, v.y, v.x * v.x)); }

Piece Read(Place place, uint4 words)
{
    Piece piece;
    float step = float(1u << ((words.z >> 28) + 7));
    float3 cell = float3(words.z & 4095, (words.z >> 12) & 4095, words.w & 4095);
    piece.middle = Turned(place, mad(step * PER_STEP, cell, -step)) + place.at;
    piece.reach = sqrt(max(max(Squared(place.x), Squared(place.y)), Squared(place.z))) * f16tof32(words.x >> 16);

    uint turn = words.w >> 14;
    piece.faces = turn != 0;
    float2 a = mad(PER_AXIS, float2(turn & 63, (turn >> 6) & 63), -1.0);
    float up = (1.0 - abs(a.x)) - abs(a.y);
    float fold = saturate(-up);
    a += select(a >= 0.0, -fold, fold);
    float3 way = float3(a, up) * rsqrt(max(mad(up, up, mad(a.x, a.x, a.y * a.y)), 1.17549435e-38));
    way = Turned(place, way);
    piece.way = way * rsqrt(max(mad(way.z, way.z, mad(way.x, way.x, way.y * way.y)), 1.17549435e-38));
    piece.spread = mad(PER_AXIS, float(turn >> 12), -1.0);
    return piece;
}

bool FacesUs(Piece piece, float3 eye, float3 sun, bool toSun)
{
    float3 to = toSun ? sun : piece.middle - eye;
    float along = mad(to.z, piece.way.z, mad(to.x, piece.way.x, to.y * piece.way.y));
    return !piece.faces || (toSun ? along > piece.spread : along < mad(piece.spread, -sqrt(Squared(to)), piece.reach));
}

float Past(float4 plane, float3 at)
{
    float per = rsqrt(mad(plane.z, plane.z, mad(plane.w, plane.w, mad(plane.x, plane.x, plane.y * plane.y))));
    return mad(at.z, per * plane.z, mad(per, plane.w, mad(at.x, per * plane.x, at.y * (per * plane.y))));
}

bool InView(Piece piece, float4 view[4], float4 lens[4])
{
    float3 at = mad(piece.middle.z, view[2].xyz, mad(piece.middle.y, view[1].xyz, piece.middle.x * view[0].xyz)) + view[3].xyz;
    float4 depth = float4(lens[0].w, lens[1].w, lens[2].w, lens[3].w);
    float4 across = float4(lens[0].x, lens[1].x, lens[2].x, lens[3].x);
    float4 up = float4(lens[0].y, lens[1].y, lens[2].y, lens[3].y);
    float least = min(min(Past(depth + across, at), Past(depth - across, at)), min(Past(depth - up, at), Past(depth + up, at)));
    return piece.reach > 0.0 && least >= -piece.reach;
}

float Whole(float x) { return asfloat(asuint(x) & 0x7f800000); }

int Doublings(float x) { return int((asuint(x) + 0x7fffff) >> 23) - 127; }

float Halved(int times) { return asfloat(uint(max(127 - times, 0)) << 23); }

Square Covered(float2 least, float2 most, float2 screen)
{
    Square square;
    square.size = float2(Whole(screen.x * 0.5), Whole(screen.y * 0.5));
    float2 first = floor(square.size * float2(mad(least.x, 0.5, 0.5), mad(most.y, -0.5, 0.5)));
    float2 last = ceil(square.size * float2(mad(most.x, 0.5, 0.5), mad(least.y, -0.5, 0.5)));
    int level = max(Doublings(max(last.x - first.x, last.y - first.y)) - 1, 0);
    square.finer = max(level - 1, 0);
    square.per = Halved(square.finer);
    square.from = int2(floor(square.per * first));
    square.count = int2(ceil(square.per * last)) - square.from;
    if (any(square.count > 4))
    {
        square.finer = level;
        square.per = Halved(level);
        square.from = int2(floor(square.per * first));
        square.count = int2(ceil(square.per * last)) - square.from;
    }
    return square;
}

struct Corner
{
    float2 at;
    float2 last;
    uint level;
};

// The level as it was chosen, with no regard for how many there are, and each texel kept inside it: a piece too large for
// the chain then reads nothing, which is far, and is drawn.
Corner FirstTexel(Square square)
{
    Texture2D<float4> farTex = ResourceDescriptorHeap[FAR_VIEW];
    Corner corner;
    uint2 held;
    uint levels;
    corner.level = uint(square.finer);
    farTex.GetDimensions(corner.level, held.x, held.y, levels);
    corner.last = float2(held) - 1.0;
    corner.at = floor(mad((float2(square.from) + 0.5) * rcp(floor(square.per * square.size)), float2(held), -0.5));
    return corner;
}

bool Uncovered(Piece piece, float4 sight[4], float2 screen)
{
    float3 low = piece.middle - piece.reach;
    float3 high = piece.middle + piece.reach;
    float4 xs[2] = {sight[0] * low.x, sight[0] * high.x};
    float nearest = -1.0;
    float2 least = 1.0;
    float2 most = -1.0;
    [unroll] for (uint i = 0; i < 8; ++i)
    {
        float4 at = mad(sight[2], i & 4 ? high.z : low.z, mad(sight[1], i & 2 ? high.y : low.y, xs[i & 1])) + sight[3];
        float per = rcp(at.w);
        nearest = max(nearest, at.z <= at.w ? at.z * per : 1.0);
        least = min(least, at.xy * per);
        most = max(most, at.xy * per);
    }
    if (!(nearest < 1.0))
        return true;

    Square square = Covered(least, most, screen);
    Corner corner = FirstTexel(square);
    int4 x = int4(min(max(corner.at.x + float4(min(int4(0, 1, 2, 3), square.count.x - 1)), 0.0), corner.last.x));
    int4 y = int4(min(max(corner.at.y + float4(min(int4(0, 1, 2, 3), square.count.y - 1)), 0.0), corner.last.y));
    Texture2D<float4> farTex = ResourceDescriptorHeap[FAR_VIEW];
    float shut = 1.0;
    [unroll] for (uint j = 0; j < 16; ++j)
        shut = min(shut, farTex.Load(int3(x[j & 3], y[j >> 2], corner.level)).x);
    return nearest >= (all(square.count > 0) ? shut : 1.0);
}

uint Counted(bool kept, uint at)
{
    uint count = WaveActiveCountBits(kept);
    uint first = 0;
    if (count != 0 && WaveIsFirstLane())
    {
        RWByteAddressBuffer counts = ResourceDescriptorHeap[COUNT_VIEW];
        counts.InterlockedAdd(min(at, LAST_BYTE) + (COUNT_BIAS & 12), count, first);
    }
    return WaveReadLaneFirst(first) + WavePrefixCountBits(kept);
}

void List(bool kept, uint counter, uint start, uint name)
{
    uint at = start + Counted(kept, counter);
    if (kept)
    {
        RWBuffer<uint4> list = ResourceDescriptorHeap[LIST_VIEW];
        list[min(at, LAST_ENTRY)] = name.xxxx;
    }
}

bool Kept(Piece piece, uint tests, float3 eye, float3 sun, bool toSun, float4 view[4], float4 lens[4], float4 sight[4], float2 screen)
{
    bool kept = (!(tests & 1) || FacesUs(piece, eye, sun, toSun)) && (!(tests & 2) || InView(piece, view, lens));
    if (kept && (tests & 4))
        kept = Uncovered(piece, sight, screen);
    return kept;
}

uint InPart(uint at) { return min(VIEW_BIAS, LAST_BYTE) + at; }

uint2 ViewWords(uint at)
{
    ByteAddressBuffer view = ResourceDescriptorHeap[VIEW_VIEW];
    return view.Load2(InPart(at));
}

float4 View(uint at)
{
    ByteAddressBuffer view = ResourceDescriptorHeap[VIEW_VIEW];
    return asfloat(view.Load4(InPart(at)));
}

Place Placed(Block things, uint4 thing, bool still, uint table)
{
    if (!(thing.y & 0x40000000))
        return PlaceAt(things, table + (thing.y & 0xffffff) * 48);
    uint index = thing.w >> 16;
    uint size = (thing.z >> 22) & 252;
    if (still && size != 0)
        index = things.Load(index * size + ((thing.z & 0xffffff) << 4)) & (0xffffffffu >> (24 & ~(thing.z >> 27)));
    uint at = index * ((thing.y >> 22) & 252) + ((thing.y & 0xffffff) << 4);
    Place place = PlaceAt(things, at);
    float4 camera = View(0xcc);
    if (thing.y & 0x80000000)
    {
        float2 tile = Tile(things.Load(at + 100)) - Tile(asuint(camera.w));
        place.at = mad(float3(TILE, TILE, 0.0), float3(tile, 0.0), place.at - camera.xyz);
    }
    else
        place.at = FromCamera(place.at, camera);
    return place;
}

int Bone(Block mesh, uint4 head, uint index)
{
    if (head.x & 0x20000000)
        return (head.x >> 17) & 4095;
    uint at = (((head.x << 4) & 0x1ffff0) | 12) + (head.z << 1) + (head.y << 2) + (index << 1);
    uint two = mesh.Load(at & ~3);
    return int(at & 2 ? two : two << 16) >> 16;
}

Place Bent(Block things, Place place, int bone, uint bones, uint set, uint base)
{
    if (set != 0)
    {
        uint n = base + bone;
        uint words = things.Load(set + ((n >> 2) & 1020));
        uint bit = 1u << (n & 15);
        bone = n & 0xfffff000;
        if (words & bit)
            bone |= (words >> 16) + countbits(words & (bit - 1)) + 1;
    }
    Place bend = PlaceAt(things, bones + bone * 48);
    Place both;
    both.x = Turned(place, float3(bend.x.x, bend.y.x, bend.z.x));
    both.y = Turned(place, float3(bend.x.y, bend.y.y, bend.z.y));
    both.z = Turned(place, float3(bend.x.z, bend.y.z, bend.z.z));
    both.at = Turned(place, bend.at) + place.at;
    return both;
}

#if WALLS
bool Within(Piece piece)
{
    ByteAddressBuffer view = ResourceDescriptorHeap[VIEW_VIEW];
    uint count = view.Load(InPart(0x1c4));
    bool within = piece.reach > 0.0;
    [unroll] for (uint i = 0; i < 12; ++i)
    {
        float4 wall = View(0x104 + 16 * i);
        within = within && (i >= count || mad(piece.middle.x, wall.x, mad(piece.middle.y, wall.y, mad(wall.z, piece.middle.z, wall.w))) >= -piece.reach);
    }
    return within;
}
#endif

float2 Screen()
{
    ByteAddressBuffer frame = ResourceDescriptorHeap[FRAME_VIEW];
    return asfloat(frame.Load2(min(FRAME_BIAS, LAST_BYTE) + 0x44));
}

void Sorted(Block things, Block mesh, uint4 thing, uint2 more, uint table, uint thread)
{
    uint index = (thing.w & 0xffff) + thread;
    uint4 head = mesh.Load4(0);
    uint4 words = mesh.Load4(12 + (index << 4));
    if ((head.x & 0x1ffff) <= index)
        return;

    bool still = int(more.x) >= 0;
    Place place = Placed(things, thing, still, table);
    bool free = false;
    if (!still)
    {
        int bone = Bone(mesh, head, index);
        free = bone < 0;
        if (!free)
            place = Bent(things, place, bone, (thing.z & 0xffffff) << 4, (more.y & 0xffffff) << 4, (more.y >> 24) << 8 | thing.z >> 24);
    }
    uint tests = thing.x >> 24;
#if WALLS
    float4 ball = View(0xf4);
    bool near = (passCb[0].x & 0x10000000) && ball.w > 0.0;
    bool walls = passCb[0].x & 0x08000000;
    bool kept = free || !((tests & 7) || walls || near);
#else
    bool kept = free || !(tests & 7);
#endif
    if (!kept)
    {
        float4 view[4] = {View(0x0c), View(0x1c), View(0x2c), View(0x3c)};
        float4 lens[4] = {View(0x4c), View(0x5c), View(0x6c), View(0x7c)};
        float4 sight[4] = {View(0x8c), View(0x9c), View(0xac), View(0xbc)};
        float2 screen = Screen();
        Piece piece = Read(place, words);
#if WALLS
        if (near && !(sqrt(Squared(piece.middle - ball.xyz)) < abs(ball.w + piece.reach)))
            return;
        if (walls && !Within(piece))
            return;
#endif
        kept = Kept(piece, tests, View(0xe8).xyz, View(0xdc).xyz, tests & 8, view, lens, sight, screen);
    }
    uint counter = ((more.x >> 20) & 1023) * (passCb[0].x & 0x3ffffff);
    List(kept, counter, more.x & 0xfffff, (thing.w & 0xffff0000) | index);
}

[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint thread : SV_GroupIndex)
{
    uint2 tables = ViewWords(0);
    Block things = Opened(passCb[0].y & 0x7ffffff);
    uint at = tables.x + (group.x + FIRST_GROUP) * 24;
    uint4 thing = things.Load4(at);
    uint2 more = things.Load2(at + 16);
    Sorted(things, Opened(thing.x & 0xffffff), thing, more, tables.y, thread);
}
