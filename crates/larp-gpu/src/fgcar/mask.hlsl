// Marks the player's car for FSR 3.1 frame generation (crates/larp-gpu/src/fgcar).
//
// The stencil marks every vehicle alike (0x42 body, 0x41 person, 0x40 other),
// so the car is the still body pixel nearest to where the chase camera holds
// it (Anchor); bodies at about its depth seed the mark, which then spreads
// over vehicle pixels until the depth jumps. Around the car's box the field
// also marks a fading zone where its shadow can fall.
//
// PASS 0 NEAREST, 1 MARK, 2 ROWS, 3 COLUMNS, 4 FIELD, 5 BOX, 6 UNDER, 9 ABOVE,
// run as NEAREST, MARK, ROWS/COLUMNS, BOX, UNDER, ABOVE, FIELD. 7 and 8 are
// ROWS and COLUMNS, and 10 ABOVE, for lines of at most 1024 pixels, for a
// quarter of their time on the card.
//
// Each pass runs where it can change something only: NEAREST and MARK around
// Anchor, a spread on the lines marked since the last spread along them, UNDER,
// ABOVE and FIELD where BOX says (indirect). Nothing is cleared: a mark is this
// frame's Stamp, and what older frames left is not.

Texture2D<uint2> Stencil : register(t0);
Texture2D<float2> Motion : register(t1);
Texture2D<float> Depth : register(t2);
Texture2D<uint> MarkBefore : register(t3);   // the previous frame's mark: StampBefore where marked
RWTexture2D<uint> Mark : register(u0);       // this frame's mark, render size: Stamp where marked
RWTexture2D<float2> Field : register(u1);    // the distortion field, render size
RWByteAddressBuffer Facts : register(u2);    // what the passes tell each other (the places below)
RWByteAddressBuffer Groups3 : register(u3);  // the groups of UNDER, FIELD and ABOVE (indirect arguments)
RWTexture2D<uint> Above : register(u4);      // the last marked row at or above each pixel, and 1 (0 none):
                                             // this frame's in the low half, the previous one's in the high

// The places of Facts.
static const uint BoxAt = 0;       // the mark's least x and y, most x and y
static const uint NearAt = 16;     // BelowPx, the strip's side, the first pixel of FIELD
static const uint RoadAt = 32;     // RoadMotionPx; then, by the frame's parity, the candidate nearest Anchor
static const uint NearestAt = 36;  // (packed, complemented; the other frame's is made none for it)
static const uint ExtentAt = 48;   // where the marks lie, UNDER's too, kept for the next frame
static const uint RegionAt = 64;   // where the field may not be 0, kept for the next frame
static const uint BeforeAt = 80;   // the previous frame's ExtentAt
static const uint AboveAt = 96;    // the first column, first row and last row of ABOVE
static const uint LinesAt = 256;   // 4096 columns, then 4096 rows: when each was last marked

uint LineAt(uint axis, uint i) { return LinesAt + (axis * 4096 + i) * 4; }

cbuffer Settings : register(b0)
{
    uint2 RenderSize;
    uint2 VectorsSize;    // the part of the motion vector texture in use
    float2 MotionScale;   // motion vectors to pixels of VectorsSize
    uint StencilBits;     // the stencil bits of anything a vehicle is made of
    uint SeedMask;        // (stencil & SeedMask) == SeedValue: a vehicle's body
    uint SeedValue;
    uint DepthInverted;   // 1: depth 1 is near
    uint BeforeValid;     // 0: no previous frame's mark (reset): the field's y is its x
    float Unit;           // the field's value for a marked pixel: under half a pixel
    float ZoneUnit;       // one pixel: the zone is 0.26 to 0.38 of it, for its weight
    uint ShadowZone;      // 1: mark the shadow's zone
    float Zoom;           // from the previous frame to this: the field of view's change (1 none)
    uint Stamp;           // this frame's: 16 more than the previous one's, never 0
    uint StampBefore;     // the previous frame's
    uint Round;           // the spread's number in the frame, from 0
    uint2 Origin;         // the first pixel of NEAREST and MARK
}

uint NearestNow() { return NearestAt + ((Stamp >> 4) & 1) * 4; }

// The zoom, 16 bits in the field's row 0 (x, highest first, 0 or Unit), for
// the patched passes; it covers 1 +- ZoomRange.
static const uint ZoomBits = 16;
static const float ZoomRange = 0.1f;

uint ZoomCode()
{
    return uint(clamp(round((Zoom - 1.0f) * (32768.0f / ZoomRange)) + 32768.0f, 1.0f, 65534.0f));
}

// The field's row 0 at `x` under ZoomBits.
float2 ZoomField(uint x) { return float2(((ZoomCode() >> (ZoomBits - 1 - x)) & 1u) != 0 ? Unit : 0.0f, 0.0f); }

// How far the zoom moves a pixel still against the camera (the car), in render pixels.
float ZoomPx(int2 p)
{
    return length(float2(p) + 0.5f - 0.5f * float2(RenderSize)) * abs(1.0f - 1.0f / max(Zoom, 0.5f));
}

// The most a car pixel may move between real frames, in render pixels.
static const float StillPx = 4.0f;
// A pixel the previous frame marked as the car stays a candidate while it moves
// at most this: at a low frame rate the car shifts further than StillPx between
// real frames (steering, bumps), and without a seed the fixes drop out for that
// frame.
static const float HeldPx = 24.0f;
// Where the chase camera holds the car, in fractions of the screen.
static const float2 Anchor = float2(0.5f, 0.75f);
// No seed further from Anchor than this, in fractions of the screen's height.
static const float AnchorReach = 0.15f;
// Seeds: candidates within this ratio of distance from the camera of the nearest to Anchor.
static const float SeedDepthRatio = 1.25f;
// Neighbours further apart in distance than this ratio are not joined.
static const float JumpRatio = 1.04f;
// The field reaches this far past the mark, in render pixels (bilinear
// lookups, anti-aliased outline).
static const int Dilate = 2;
// A strip under the body, which the stencil leaves out (underside, contact
// shadow): BelowShare of the height plus half the road's motion, at most
// MostBelowShare. Its weight falls from 1 at the body to 0, stored as 0.41 to
// 0.43 of a pixel, or 0.44 to 0.46 in x where it is also the shadow's zone.
static const float BelowShare = 0.025f;
static const float MostBelowShare = 0.12f;

float StripLevel(float weight, bool zone)
{
    return Unit * ((zone ? 0.44f : 0.41f) + 0.02f * saturate(weight)) / 0.49f;
}

// The strip also fades out sideways past the body, by this share of its depth.
static const float SideShare = 0.5f;
static const int SideLeastPx = 4;
static const int SideMostPx = 32;
// UNDER: with the road moving at least this fast (render pixels per real
// frame), what under the car moves at most this share of it moves with the car.
static const float UnderLeastRoadPx = 12.0f;
static const float UnderStillShare = 0.2f;

// A pixel's motion between real frames, in render pixels.
float MotionPx(int2 p)
{
    const float2 toVectors = float2(VectorsSize) / float2(RenderSize);
    const uint2 v = min(uint2((float2(p) + 0.5f) * toVectors), VectorsSize - 1);
    return length(Motion.Load(int3(v, 0)) * MotionScale / toVectors);
}

bool NoBox(uint4 box) { return box.x > box.z || box.y > box.w; }

// The road's motion just under the car, in render pixels: 0 without a box.
float RoadMotionPx(uint4 box)
{
    if (NoBox(box))
        return 0.0f;
    const int2 under = int2((box.x + box.z) / 2, min(box.w + uint(BelowShare * float(RenderSize.y)) + 2, RenderSize.y - 1));
    return MotionPx(under);
}

// How far below the body the strip reaches, in render pixels.
int BelowPx(uint4 box)
{
    const float height = float(RenderSize.y);
    return int(min(BelowShare * height + 0.5f * RoadMotionPx(box), MostBelowShare * height) + 0.5f);
}

uint4 LoadBox() { return Facts.Load4(BoxAt); }
// The shadow's zone: the car's box grown by these shares of its width to the
// sides, and of its height above and below.
static const float ZoneSides = 0.8f;
static const float ZoneAbove = 0.3f;
static const float ZoneBelow = 1.0f;

uint StencilAt(int2 p) { return Stencil.Load(int3(p, 0)).g; }
bool Vehicle(int2 p) { return (StencilAt(p) & StencilBits) != 0; }
bool Body(int2 p) { return (StencilAt(p) & SeedMask) == SeedValue; }

// Proportional to 1 / distance with either depth direction: only ratios are used.
float Nearness(int2 p)
{
    const float z = Depth.Load(int3(p, 0));
    return max(DepthInverted != 0 ? z : 1.0f - z, 1e-12f);
}

bool Joined(float a, float b) { return max(a, b) <= min(a, b) * JumpRatio; }

bool Still(int2 p) { return MotionPx(p) <= StillPx + ZoomPx(p); }

float FromAnchor(uint2 p) { return length(float2(p) + 0.5f - Anchor * float2(RenderSize)); }

// How far off this frame's box the previous frame's mark is looked for, in render pixels.
static const int Slack = 8;

// The strip's weight at p (0 none) this frame (x) and the previous one (y),
// from the nearest marked pixel above in this column or up to `side` columns
// away (sampled, at most 17).
float2 StripWeights(int2 p, uint4 box, int below, int side)
{
    const float span = float(max(below - Dilate, 1));
    const int step = max(1, side / 8);
    const int least = max(int(box.x) - Dilate - Slack, 0);
    const int most = min(int(box.z) + Dilate + Slack, int(RenderSize.x) - 1);
    const int taps = side / step;
    // From the first row past the field's reach up.
    const int row = max(p.y - Dilate - 1, 0);
    float2 best = 0.0f;
    for (int j = -taps; j <= taps; ++j)
    {
        const int k = j * step;
        const int x = p.x + k;
        if (x < least || x > most)
            continue;
        const float across = 1.0f - float(abs(k)) / float(side + 1);
        const uint both = Above[int2(x, row)];
        const int2 marked = int2(both & 0xffffu, both >> 16) - 1;
        [unroll]
        for (uint i = 0; i < 2; ++i)
        {
            const int up = max(p.y - marked[i], Dilate + 1);
            if (marked[i] >= 0 && up <= below)
                best[i] = max(best[i], (1.0f - float(up - Dilate - 1) / span) * across);
        }
    }
    return best;
}

bool Held(int2 p)
{
    return BeforeValid != 0 && MarkBefore.Load(int3(p, 0)) == StampBefore && MotionPx(p) <= HeldPx + ZoomPx(p);
}

bool Candidate(uint2 p)
{
    return FromAnchor(p) <= AnchorReach * float(RenderSize.y) && Body(int2(p)) && (Still(int2(p)) || Held(int2(p)));
}

// Distance from Anchor in the high 12 bits, nearness in the low 20.
uint Pack(uint2 p)
{
    const uint distance = min(uint(round(FromAnchor(p))), 4095u);
    return (distance << 20) | (asuint(Nearness(int2(p))) >> 11);
}

float PackedNearness(uint packed) { return asfloat((packed & 0xfffffu) << 11); }

#if PASS == 0

groupshared uint GroupNearest;

[numthreads(8, 8, 1)]
void main(uint2 at : SV_DispatchThreadID, uint t : SV_GroupIndex)
{
    const uint2 p = at + Origin;
    if (t == 0)
        GroupNearest = 0;
    // The next frame's NEAREST starts from none.
    if (all(at == 0))
        Facts.Store(NearestAt + (~(Stamp >> 4) & 1) * 4, 0);
    GroupMemoryBarrierWithGroupSync();
    if (all(p < RenderSize) && Candidate(p))
    {
        uint ignored;
        InterlockedMax(GroupNearest, ~Pack(p), ignored);
    }
    GroupMemoryBarrierWithGroupSync();
    if (t == 0 && GroupNearest != 0)
    {
        uint ignored;
        Facts.InterlockedMax(NearestNow(), GroupNearest, ignored);
    }
}

#elif PASS == 1

[numthreads(8, 8, 1)]
void main(uint2 at : SV_DispatchThreadID)
{
    const uint2 p = at + Origin;
    if (any(p >= RenderSize))
        return;
    const uint nearest = Facts.Load(NearestNow());
    if (nearest == 0 || !Candidate(p))
        return;
    const float a = Nearness(int2(p));
    const float b = PackedNearness(~nearest);
    if (max(a, b) > min(a, b) * SeedDepthRatio)
        return;
    Mark[p] = Stamp;
    // For the first spread along the rows (Round 0), and along the columns (1).
    Facts.Store(LineAt(1, p.y), Stamp);
    Facts.Store(LineAt(0, p.x), Stamp + 1);
}

#elif PASS == 2 || PASS == 3 || PASS == 7 || PASS == 8

#define ALONG_ROWS (PASS == 2 || PASS == 7)
#if PASS >= 7
#define LINE_THREADS 256
#else
#define LINE_THREADS 1024
#endif

// One line per group, 4 pixels a thread. A run's start is the prefix maximum
// of run starts; a marked pixel flags its run, and the whole run is marked.
// A line nothing was marked on since the last spread along it is left at once:
// that spread marked its runs already.
static const uint LineThreads = LINE_THREADS;
static const uint PerThread = 4;
groupshared int Carry[LineThreads];
groupshared uint Runs[LineThreads * PerThread / 32];

int2 LinePixel(uint lineIndex, uint i)
{
#if ALONG_ROWS
    return int2(i, lineIndex);
#else
    return int2(lineIndex, i);
#endif
}

[numthreads(LINE_THREADS, 1, 1)]
void main(uint3 group : SV_GroupID, uint t : SV_GroupIndex)
{
    const uint lineIndex = group.x;
    if (Facts.Load(LineAt(ALONG_ROWS ? 1 : 0, lineIndex)) < Stamp + Round)
        return;
#if ALONG_ROWS
    const uint length = min(RenderSize.x, LineThreads * PerThread);
#else
    const uint length = min(RenderSize.y, LineThreads * PerThread);
#endif
    int start[PerThread];
    bool vehicle[PerThread];
    bool marked[PerThread];
    int run = -1;
    const uint first = t * PerThread;
    bool before = first > 0 && first - 1 < length && Vehicle(LinePixel(lineIndex, first - 1));
    float beforeNear = before ? Nearness(LinePixel(lineIndex, first - 1)) : 0.0f;
    [unroll]
    for (uint k = 0; k < PerThread; ++k)
    {
        const uint i = first + k;
        vehicle[k] = i < length && Vehicle(LinePixel(lineIndex, i));
        const float near = vehicle[k] ? Nearness(LinePixel(lineIndex, i)) : 0.0f;
        if (vehicle[k] && (!before || !Joined(near, beforeNear)))
            run = int(i);
        start[k] = run;
        before = vehicle[k];
        beforeNear = near;
    }
    if (t < LineThreads * PerThread / 32)
        Runs[t] = 0;
    Carry[t] = run;
    GroupMemoryBarrierWithGroupSync();
    for (uint offset = 1; offset < LineThreads; offset <<= 1)
    {
        const int earlier = t >= offset ? Carry[t - offset] : -1;
        GroupMemoryBarrierWithGroupSync();
        Carry[t] = max(Carry[t], earlier);
        GroupMemoryBarrierWithGroupSync();
    }
    const int carried = t > 0 ? Carry[t - 1] : -1;
    [unroll]
    for (uint m = 0; m < PerThread; ++m)
    {
        start[m] = max(start[m], carried);
        marked[m] = vehicle[m] && Mark[LinePixel(lineIndex, first + m)] == Stamp;
        if (marked[m])
        {
            uint ignored;
            InterlockedOr(Runs[uint(start[m]) >> 5], 1u << (uint(start[m]) & 31), ignored);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    [unroll]
    for (uint n = 0; n < PerThread; ++n)
    {
        if (vehicle[n] && !marked[n] && ((Runs[uint(start[n]) >> 5] >> (uint(start[n]) & 31)) & 1) != 0)
        {
            Mark[LinePixel(lineIndex, first + n)] = Stamp;
            // For the next spread, along the other lines.
            Facts.Store(LineAt(ALONG_ROWS ? 0 : 1, first + n), Stamp + Round + 1);
        }
    }
}

#elif PASS == 4

// The marks of the group's pixels and of Dilate around them, each read once:
// bit 0 this frame's, bit 1 the previous frame's.
static const uint Side = 8 + 2 * uint(Dilate);
groupshared uint Marks[Side * Side];

// Whether the group's square of Marks from `corner` holds some of `extent`.
bool Meets(int2 corner, int4 extent)
{
    return all(corner <= extent.zw) && all(corner + int(Side) > extent.xy);
}

[numthreads(8, 8, 1)]
void main(uint2 at : SV_DispatchThreadID, uint2 group : SV_GroupID, uint2 inGroup : SV_GroupThreadID, uint t : SV_GroupIndex)
{
    // BelowPx, the strip's side, the first pixel of the pass.
    const uint4 near = Facts.Load4(NearAt);
    const uint2 p = at + near.zw;
    const int2 last = int2(RenderSize) - 1;
    const int2 corner = int2(near.zw + group * 8) - Dilate;
    // Far from the marks (most of the shadow's zone) there is none to read.
    const bool byNow = Meets(corner, int4(Facts.Load4(ExtentAt)));
    const bool byBefore = BeforeValid != 0 && Meets(corner, int4(Facts.Load4(BeforeAt)));
    for (uint i = t; i < Side * Side; i += 64)
    {
        const int2 q = clamp(corner + int2(i % Side, i / Side), int2(0, 0), last);
        Marks[i] = (byNow && Mark[q] == Stamp ? 1u : 0u) | (byBefore && MarkBefore.Load(int3(q, 0)) == StampBefore ? 2u : 0u);
    }
    GroupMemoryBarrierWithGroupSync();
    if (any(p >= RenderSize))
        return;
    uint around = 0;
    [unroll]
    for (uint y = 0; y <= 2 * uint(Dilate); ++y)
    {
        [unroll]
        for (uint x = 0; x <= 2 * uint(Dilate); ++x)
            around |= Marks[(inGroup.y + y) * Side + inGroup.x + x];
    }
    bool now = (around & 1u) != 0;
    bool before = (around & 2u) != 0;
    const uint4 box = LoadBox();
    const int below = int(near.x);
    const int side = int(near.y);
    const bool body = now;
    const bool bodyBefore = before;
    float weightNow = 0.0f;
    float weightBefore = 0.0f;
    // Near the box only (the previous frame's mark may lie a little off it).
    if (!NoBox(box) && int(p.y) > int(box.y) && int(p.y) <= int(box.w) + below + Slack
        && int(p.x) >= int(box.x) - side - Slack && int(p.x) <= int(box.z) + side + Slack)
    {
        if (!body || !bodyBefore)
        {
            const float2 weights = StripWeights(int2(p), box, below, side);
            weightNow = body ? 0.0f : weights.x;
            weightBefore = bodyBefore ? 0.0f : weights.y;
        }
    }
    now = body || weightNow > 0.0f;
    before = bodyBefore || weightBefore > 0.0f;
    float zone = 0.0f;
    if (!now && ShadowZone != 0)
    {
        if (box.x <= box.z && box.y <= box.w)
        {
            const float2 size = float2(box.zw - box.xy) + 1.0f;
            const float2 middle = float2(p) + 0.5f;
            // How far past the box, as a share of the growth on that side.
            const float2 lead = max(float2(box.xy) - middle, 0.0f) / (size * float2(ZoneSides, ZoneAbove));
            const float2 trail = max(middle - (float2(box.zw) + 1.0f), 0.0f) / (size * float2(ZoneSides, ZoneBelow));
            const float past = max(max(lead.x, lead.y), max(trail.x, trail.y));
            zone = saturate(2.0f * (1.0f - past));
            // Not over traffic, which moves on its own.
            if (zone > 0.0f && Vehicle(int2(p)))
                zone = 0.0f;
        }
    }
    float2 field;
    field.x = body ? Unit : (now ? StripLevel(weightNow, ShadowZone != 0) : (zone > 0.0f ? ZoneUnit * (0.26f + 0.12f * zone) : 0.0f));
    if (BeforeValid == 0)
        field.y = body || now ? (body ? Unit : StripLevel(weightNow, false)) : 0.0f;
    else
        field.y = bodyBefore ? Unit : (before ? StripLevel(weightBefore, false) : 0.0f);
    if (p.y == 0 && p.x < ZoomBits)
        field = ZoomField(p.x);
    Field[p] = field;
}

#elif PASS == 5

// The box of the mark, by the lines that hold some of it (each line a pixel was
// marked on is noted, and no other), and from it where UNDER and FIELD run.
groupshared uint Least[2];
groupshared uint Most[2];

uint3 Groups(int4 region)
{
    return any(region.xy > region.zw) ? uint3(0, 0, 0) : uint3(uint2(region.zw - region.xy) / 8 + 1, 1);
}

int4 Both(int4 a, int4 b) { return int4(min(a.xy, b.xy), max(a.zw, b.zw)); }

[numthreads(256, 1, 1)]
void main(uint t : SV_GroupIndex)
{
    if (t < 2)
    {
        Least[t] = 0xffffffffu;
        Most[t] = 0u;
    }
    GroupMemoryBarrierWithGroupSync();
    [unroll]
    for (uint axis = 0; axis < 2; ++axis)
    {
        uint least = 0xffffffffu;
        uint most = 0u;
        for (uint i = t; i < RenderSize[axis]; i += 256)
        {
            if (Facts.Load(LineAt(axis, i)) >= Stamp)
            {
                least = min(least, i);
                most = i;
            }
        }
        if (least <= most)
        {
            uint ignored;
            InterlockedMin(Least[axis], least, ignored);
            InterlockedMax(Most[axis], most, ignored);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    // FIELD may not come by.
    if (t < ZoomBits)
        Field[uint2(t, 0)] = ZoomField(t);
    if (t != 0)
        return;
    const uint4 box = uint4(Least[0], Least[1], Most[0], Most[1]);
    const float road = RoadMotionPx(box);
    const int below = BelowPx(box);
    const int side = clamp(int(SideShare * float(below)), SideLeastPx, SideMostPx);
    const int2 last = int2(RenderSize) - 1;
    const int4 none = int4(last + 1, -1, -1);
    // What the previous frame left: where its marks lie (UNDER's too), and where the
    // field may not be 0.
    int4 extent = int4(Facts.Load4(ExtentAt));
    int4 region = int4(Facts.Load4(RegionAt));
    if (all(region == 0))
    {
        // The first frame: none yet.
        extent = none;
        region = none;
    }
    const int4 around = int4(-Dilate, -Dilate, Dilate, Dilate);
    int4 now = any(extent.xy > extent.zw) ? none : extent + around;
    int4 marks = none;
    int4 under = none;
    // The columns and rows the strips look for marks in.
    int4 above = none;
    if (!NoBox(box))
    {
        above = int4(max(int(box.x) - Dilate - Slack, 0), max(int(box.y) + 1 - below, 0),
                     min(int(box.z) + Dilate + Slack, last.x), min(int(box.w) + below + Slack, last.y));
        marks = int4(box.xy, box.z, int(box.w) + below);
        under = int4(box.x, (box.y + box.w) / 2, box.z, min(int(box.w) + below, last.y));
        now = Both(now, marks + around);
        // The strips under the body and beside it.
        now = Both(now, int4(int(box.x) - side - Slack, box.y, int(box.z) + side + Slack, int(box.w) + below + Slack));
        if (ShadowZone != 0)
        {
            const float2 size = float2(box.zw - box.xy) + 1.0f;
            now = Both(now, int4(int2(floor(float2(box.xy) - size * float2(ZoneSides, ZoneAbove))) - 2,
                                 int2(ceil(float2(box.zw) + size * float2(ZoneSides, ZoneBelow))) + 2));
        }
    }
    now = any(now.xy > now.zw) ? none : int4(max(now.xy, 0), min(now.zw, last));
    // Where the previous frame's field was not 0, this one's is written too.
    const int4 written = Both(now, region);
    Facts.Store4(BoxAt, box);
    Facts.Store4(NearAt, uint4(below, side, written.xy));
    Facts.Store(RoadAt, asuint(road));
    Facts.Store4(ExtentAt, uint4(marks));
    Facts.Store4(RegionAt, uint4(now));
    Facts.Store4(BeforeAt, uint4(extent));
    Facts.Store3(AboveAt, uint3(above.xy, above.w));
    Groups3.Store3(0, Groups(under));
    Groups3.Store3(12, Groups(written));
    // One group a column.
    Groups3.Store3(24, uint3(uint(max(above.z - above.x + 1, 0)), 1, 1));
}

#elif PASS == 6

// Below the car's middle: vehicle pixels at the car's depth (exhaust, hitch),
// and at speed whatever stays with the car, join the mark.
[numthreads(8, 8, 1)]
void main(uint2 at : SV_DispatchThreadID)
{
    const uint4 box = LoadBox();
    const uint2 p = at + uint2(box.x, (box.y + box.w) / 2);
    if (any(p >= RenderSize) || p.x > box.z || int(p.y) > int(box.w) + int(Facts.Load(NearAt)))
        return;
    if (Mark[p] == Stamp)
        return;
    // Whatever its motion vectors say: the title may give them none.
    const uint nearest = Facts.Load(NearestNow());
    if (nearest != 0 && Vehicle(int2(p)))
    {
        const float a = Nearness(int2(p));
        const float b = PackedNearness(~nearest);
        if (max(a, b) <= min(a, b) * SeedDepthRatio)
        {
            Mark[p] = Stamp;
            return;
        }
    }
    const float road = asfloat(Facts.Load(RoadAt));
    if (road >= UnderLeastRoadPx && MotionPx(int2(p)) <= max(StillPx, UnderStillShare * road) + ZoomPx(int2(p)))
        Mark[p] = Stamp;
}

#elif PASS == 9 || PASS == 10

// One column per group, 4 pixels a thread: the prefix maximum of marked rows.
#if PASS == 10
#define COLUMN_THREADS 256
#else
#define COLUMN_THREADS 1024
#endif
groupshared uint2 Last[COLUMN_THREADS];

[numthreads(COLUMN_THREADS, 1, 1)]
void main(uint3 group : SV_GroupID, uint t : SV_GroupIndex)
{
    const uint3 where = Facts.Load3(AboveAt);
    const uint x = where.x + group.x;
    const uint first = where.y + t * 4;
    uint2 marked[4];
    uint2 run = 0;
    [unroll]
    for (uint k = 0; k < 4; ++k)
    {
        const uint2 q = uint2(x, first + k);
        if (q.y <= where.z)
        {
            if (Mark[q] == Stamp)
                run.x = q.y + 1;
            if (BeforeValid != 0 && MarkBefore.Load(int3(q, 0)) == StampBefore)
                run.y = q.y + 1;
        }
        marked[k] = run;
    }
    Last[t] = run;
    GroupMemoryBarrierWithGroupSync();
    for (uint offset = 1; offset < COLUMN_THREADS && offset * 4 <= where.z - where.y; offset <<= 1)
    {
        const uint2 earlier = t >= offset ? Last[t - offset] : uint2(0, 0);
        GroupMemoryBarrierWithGroupSync();
        Last[t] = max(Last[t], earlier);
        GroupMemoryBarrierWithGroupSync();
    }
    const uint2 carried = t > 0 ? Last[t - 1] : uint2(0, 0);
    [unroll]
    for (uint m = 0; m < 4; ++m)
    {
        const uint2 q = uint2(x, first + m);
        if (q.y <= where.z)
        {
            const uint2 both = max(marked[m], carried);
            Above[q] = both.x | (both.y << 16);
        }
    }
}

#endif
