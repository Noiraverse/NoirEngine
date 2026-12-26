// The lists of a Ui, with one record for each box, letter, triangle, piece of a line or picture.
cbuffer Frame : register(VALUES)
{
  // From the size that the program draws in to that of the window, from -1 to 1: how much larger, then the place of 0, 0.
  float4 area;
  // The first record of this draw, where the records begin, and how the picture is read: 1 when its colors have their alpha in them,
  // and 2 when it has none. The last one is where the table of letters
  // begins, for records that have the rest in them, or 0.
  uint4 from;
  // Half of the size that is drawn into, in its own dots, and 1 when each dot is drawn from several samples.
  float4 dots;
};

// Four numbers at each place. A record has what it is and where its numbers begin, its color, and two more for a line.
ByteAddressBuffer lists : register(t0, space0);

Texture2D picture0 : register(t0, space2);
SamplerState smooth : register(s0, space2);
// The one that records of whole pictures show, between letters from the first one.
Texture2D whole0 : register(t0, space3);
SamplerState whole_smooth : register(s0, space3);

// What a dot is part of. `read` is how the picture is read, times 8, or of a frame, 8 when its edges may cover a part of a dot.
static const uint a_picture = 0;
static const uint no_picture = 1;
static const uint a_round_box = 2;
// All of `whole0`.
static const uint a_whole = 3;
static const uint a_frame = 4;

// Few numbers, because cards take as long for these as for the rest of a small box.
struct Dot
{
  float4 position : SV_Position;
  // The place on the picture. Or how far a dot is from the corner of a round box, and the size of that. Or the edges of what is inside of a
  // frame, in dots.
  float4 at : TEXCOORD0;
  float4 color : TEXCOORD1;
  // What it is and `read`. Then where the corner of a round box begins on the picture, with 16 bits each, its size, and how far it reaches
  // there. Or the color of what is inside of a frame.
  nointerpolation uint4 what : TEXCOORD2;
};

float4 four(uint place)
{
  return asfloat(lists.Load4(place * 16));
}

float2 place_on(uint at)
{
  return float2(at & 0xffff, at >> 16) / 65536;
}

// The way out of the line in a record of `ui.packed`.
float2 way_out(uint place)
{
  float4 ends = float4(asfloat(lists.Load2(place * 16 + 8)), asfloat(lists.Load2(place * 16 + 16)));
  float2 along = ends.zw - ends.xy;
  return float2(along.y, -along.x) / max(length(along), 0.000001);
}

// A place in dots, as cards round it for the edges of a triangle.
float2 in_dots(float2 spot)
{
  return floor((spot * area.xy + area.zw + 1) * dots.xy * 256 + 0.5) / 256;
}

// A record of `ui.packed`, as packs.na writes it. Each four corners are two triangles, and up to four of those are for letters.
Dot ready(uint i, uint n)
{
  uint4 what = lists.Load4((from.y + (from.x + n) * 2) * 16);
  uint4 rest = lists.Load4((from.y + (from.x + n) * 2 + 1) * 16);
  uint kind = what.x >> 28;
  if (kind >= 12)
  {
    // A triangle with one color, and 12 bits of alpha for each corner.
    if (i >= 4)
      return (Dot)0;
    float2 at = asfloat(i == 0 ? what.zw : i == 1 ? rest.xy : rest.zw);
    uint much = i == 0 ? what.x & 4095 : i == 1 ? what.x >> 12 & 4095 : (what.x >> 24 & 15) + (what.y >> 24) * 16;
    Dot t = (Dot)0;
    t.position = float4(at * area.xy + area.zw, 0, 1);
    t.color = float4((what.y >> uint3(16, 8, 0) & 255) / 255.0, much / 4095.0);
    t.what.x = no_picture;
    return t;
  }
  if (kind >= 8)
  {
    // One of up to four letters. In the table are where it begins from its place in the record, its size, and both ends on the picture.
    uint which = what.w >> i / 4 * 8 & 255;
    uint letter = (from.w + ((what.x & 0x7fffffff) + which) * 2) * 16;
    float2 start = float2(asfloat(rest)[i / 4], asfloat(what.z)) + asfloat(lists.Load2(letter + 4));
    what.zw = asuint(start);
    rest.xy = asuint(start + (which ? asfloat(lists.Load2(letter + 12)) : 0));
    rest.zw = lists.Load2(letter + 20);
    what.x = 0;
    kind = 1;
  }
  else if (i >= 4)
    // The others have only two triangles.
    return (Dot)0;
  uint corner = i & 3;
  float2 way = float2(corner & 1, corner >> 1);
  float2 a = asfloat(what.zw);
  float2 b = asfloat(rest.xy);
  float2 spot = float2(corner & 1 ? b.x : a.x, corner >> 1 ? b.y : a.y);
  Dot d;
  d.what = uint4(kind == 0 ? no_picture : a_picture, 0, 0, 0);
  d.color = float4((what.y >> uint3(16, 8, 0) & 255) / 255.0, 1 - (what.y >> 24) / 255.0);
  d.at = float4(way, 0, 0);
  if (kind == 0)
  {
    spot = float2(corner & 1 ? a.x + b.x : a.x, corner >> 1 ? a.y + b.y : a.y);
    if (what.x & 1)
    {
      // A frame, 2 wide and with open corners.
      d.what = uint4(a_frame + 8 * uint(dots.z), rest.z, 0, 0);
      d.at = float4(in_dots(a + 2), in_dots(a + b - 2));
    }
  }
  else if (kind == 1 && what.x & 1)
    d.what.x = a_whole + 8 * from.z;
  else if (kind == 1)
  {
    float2 first = place_on(rest.z);
    float2 end = place_on(rest.w);
    d.at.xy = float2(corner & 1 ? end.x : first.x, corner >> 1 ? end.y : first.y);
  }
  else if (kind == 2)
  {
    d.what = uint4(a_round_box, rest.z, rest.w, asuint((what.x & 0xfffff) / 65536.0));
    d.at = float4(way * (b - a), b - a);
  }
  else
  {
    // A line: which way it goes, and how far it reaches to each side. 4 and 6 go on from the one before, 5 and 6 into the next one,
    // and 7 is the gap between the two.
    uint here = from.y + (from.x + n) * 2;
    float2 side = way_out(here);
    bool end = corner & 1;
    if (kind == 7)
      side = way_out(end ? here + 2 : here - 2);
    else if (end ? kind >= 5 : kind == 4 || kind == 6)
    {
      side = (side + way_out(end ? here + 2 : here - 2)) / 2;
      side *= min(1 / max(dot(side, side), 0.000001), 3);
    }
    side *= asfloat(rest.w);
    spot = (end ? b : a) + (corner >> 1 ? side : -side);
    d.at.xy = place_on(rest.z) + float2(corner >> 1 ? (what.x & 0xfffff) / 65536.0 : 0, 0);
  }
  d.position = float4(spot * area.xy + area.zw, 0, 1);
  return d;
}

Dot vs(uint i : SV_VertexID, uint n : SV_InstanceID)
{
  if (from.w)
    return ready(i, n);
  uint4 what = lists.Load4((from.y + from.x + n) * 16);
  uint kind = what.x >> 28;
  uint place = what.x & 0xfffffff;
  // The corners of its two triangles: left top, right top, left bottom, right bottom.
  uint corner = i;
  float2 way = float2(corner & 1, corner >> 1);
  // The first byte says how much of the color is missing.
  float4 color = float4((what.y >> uint3(16, 8, 0) & 255) / 255.0, 1 - (what.y >> 24) / 255.0);
  float2 spot;
  float4 at = float4(way, 0, 0);
  Dot d;
  d.what = uint4((kind == 0 ? no_picture : a_picture) + 8 * from.z, 0, 0, 0);
  if (kind == 1)
  {
    // A letter: left, top, right and bottom, and the same on its picture.
    float4 box = four(place);
    float4 part = four(place + 1);
    spot = float2(corner & 1 ? box.z : box.x, corner >> 1 ? box.w : box.y);
    at.xy = float2(corner & 1 ? part.z : part.x, corner >> 1 ? part.w : part.y);
    if (part.w < 0)
    {
      // A round box. The picture has a quarter of a circle, from its outer edge to its middle.
      uint2 first = uint2(part.xy * 65536 + 0.5);
      d.what = uint4(a_round_box + 8 * from.z, first.x + (first.y << 16), asuint(-part.w), asuint(part.z));
      at = float4(way * (box.zw - box.xy), box.zw - box.xy);
    }
  }
  else if (kind == 2 || kind == 4)
  {
    // A triangle, with a color at each corner. The second one is nothing.
    uint k = place + min(i, 2) * 2;
    float4 a = four(k);
    float4 b = four(k + 1);
    spot = a.xy;
    color = float4(a.zw, b.xy);
    at.xy = b.zw;
    if (kind == 4)
      d.what.x = no_picture;
  }
  else if (kind == 3)
  {
    // A piece of a line: four corners, and a row of dots in the picture that goes across it.
    float4 two = four(place + (corner >> 1));
    spot = corner & 1 ? two.zw : two.xy;
    float side = what.w & 0xffff;
    float x = (what.z >> 16) + 0.5;
    at.xy = float2(corner >> 1 ? x + (what.w >> 16) : x, (what.z & 0xffff) + 0.5) / side;
  }
  else
  {
    // A box or a whole picture: left, top, width and height.
    float4 box = four(place);
    spot = float2(corner & 1 ? box.x + box.z : box.x, corner >> 1 ? box.y + box.w : box.y);
  }
  d.position = float4(spot * area.xy + area.zw, 0, 1);
  d.at = at;
  d.color = color;
  return d;
}

float4 ps(Dot d) : SV_Target
{
  uint kind = d.what.x & 7;
  uint read = d.what.x >> 3;
  // Most of a window is boxes without a picture.
  if (kind == no_picture)
    return d.color;
  if (kind == a_frame)
  {
    // How much of this dot is between the upper and lower edge of what is inside, and between the left and right one.
    float4 far = float4(d.position.xy - d.at.xy, d.at.zw - d.position.xy);
    float2 between = read ? min(saturate(far.xy + 0.5), saturate(far.zw + 0.5)) : (far.xy >= 0 && far.zw > 0);
    float inside = between.x * between.y;
    float edge = (max(between.x, between.y) - inside) * d.color.a;
    inside *= 1 - (d.what.y >> 24) / 255.0;
    float3 color = (d.what.y >> uint3(16, 8, 0) & 255) / 255.0;
    return float4((d.color.rgb * edge + color * inside) / max(edge + inside, 0.0001), edge + inside);
  }
  float2 at = d.at.xy;
  if (kind == a_round_box)
    // The four corners are the same, and between them it stays as at their end.
    at = place_on(d.what.y) + min(min(at, d.at.zw - at) / asfloat(d.what.z), 1) * asfloat(d.what.w);
  float4 color;
  if (kind == a_whole)
    color = whole0.SampleLevel(whole_smooth, at, 0);
  else
    color = picture0.SampleLevel(smooth, at, 0);
  if (read == 2)
    color.a = 1;
  else if (read == 1)
    color.rgb /= max(color.a, 0.001);
  return d.color * color;
}
