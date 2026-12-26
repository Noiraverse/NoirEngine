
// A corner that hangs on up to 4 bones, and how much on each. Each bone has three rows with 4 numbers.
ByteAddressBuffer bones : register(t0, space0);

struct Hung
{
  float3 place : TEXCOORD0;
  float3 normal : TEXCOORD1;
  float2 at : TEXCOORD2;
  float2 second : TEXCOORD3;
  float4 color : TEXCOORD4;
  uint4 on : TEXCOORD5;
  float4 much : TEXCOORD6;
};

Dot vs_bones(Hung c)
{
  float3x4 m = 0;
  for (int i = 0; i < 4; i++)
  {
    uint from = c.on[i] * 48;
    m += c.much[i] * float3x4(asfloat(bones.Load4(from)), asfloat(bones.Load4(from + 16)), asfloat(bones.Load4(from + 32)));
  }
  Dot d;
  float4 place = mul(spot, float4(mul(m, float4(c.place, 1)), 1));
  d.position = mul(camera, float4(place.xyz, 1));
  d.place = place.xyz;
  float3x3 sides = float3x3(cross(m[1].xyz, m[2].xyz), cross(m[2].xyz, m[0].xyz), cross(m[0].xyz, m[1].xyz));
  float mirror = dot(m[0].xyz, sides[0]) < 0 ? -1 : 1;
  d.normal = mul((float3x3)spot, mul(sides, c.normal) * mirror);
  d.at = float4(c.at, c.second);
  d.color = c.color;
  return d;
}
