// What every shader can use. Noice puts this in front of it. VALUES is where the values are, which differs between vs and ps.
cbuffer Values : register(VALUES)
{
  row_major float4x4 camera;
  row_major float4x4 spot;
  float3 eye;
  float time;
  float2 size;
  float2 mouse;
  float down;
  int which;
  int copied;
  float3 paint;
  float4 numbers[2];
};

// Only for vs: the place, the size, the turn and the color of each copy.
ByteAddressBuffer copies : register(t0, space0);

// Only for ps: picture0.Sample(smooth, p.at). They aren't a list, because Vulkan would want that in another way.
Texture2D picture0 : register(t0, space2);
Texture2D picture1 : register(t1, space2);
Texture2D picture2 : register(t2, space2);
Texture2D picture3 : register(t3, space2);
SamplerState smooth : register(s0, space2);

struct Corner
{
  float3 place : TEXCOORD0;
  float3 normal : TEXCOORD1;
  float2 at : TEXCOORD2;
  uint copy : SV_InstanceID;
};

struct Dot
{
  float4 position : SV_Position;
  float3 place : TEXCOORD0;
  float3 normal : TEXCOORD1;
  float2 at : TEXCOORD2;
  float3 color : TEXCOORD3;
  nointerpolation uint copy : TEXCOORD4;
};

// A corner as the camera sees it, with its mesh at its spot.
Dot seen(Corner c)
{
  Dot d;
  float3 place = mul(spot, float4(c.place, 1)).xyz;
  d.normal = mul((float3x3)spot, c.normal);
  d.color = paint;
  if (copied)
  {
    float4 to = asfloat(copies.Load4(c.copy * 24));
    uint2 more = copies.Load2(c.copy * 24 + 16);
    float2 way;
    sincos(asfloat(more.x), way.y, way.x);
    way *= to.w;
    place = to.xyz + float3(way.x * c.place.x + way.y * c.place.z, to.w * c.place.y, way.x * c.place.z - way.y * c.place.x);
    d.normal = float3(way.x * c.normal.x + way.y * c.normal.z, to.w * c.normal.y, way.x * c.normal.z - way.y * c.normal.x);
    d.color = (more.yyy >> uint3(16, 8, 0) & 255) / 255.0;
  }
  d.position = mul(camera, float4(place, 1));
  d.place = place;
  d.at = c.at;
  d.copy = c.copy;
  return d;
}

// One triangle that covers the whole window, for shaders without a vs.
Dot noice_window(uint i : SV_VertexID)
{
  Dot d;
  d.at = float2(i == 1 ? 2 : 0, i == 2 ? 2 : 0);
  d.position = float4(d.at.x * 2 - 1, 1 - d.at.y * 2, 0, 1);
  d.place = 0;
  d.normal = 0;
  d.color = paint;
  d.copy = 0;
  return d;
}
#line 1
