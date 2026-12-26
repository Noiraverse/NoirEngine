// Draws what the 2D lights fall on, for game_lights.na: one turned rectangle for each copy, with a color, or a part of a
// picture. After a change, glslangValidator makes the .spv files again:
//   glslangValidator -D -V --target-env vulkan1.1 -S vert -e corner -o lights-vs.spv lights.hlsl
//   glslangValidator -D -V --target-env vulkan1.1 -S frag -e dot -o lights-ps.spv lights.hlsl
[[vk::binding(0, 0)]] cbuffer Values
{
  // How wide and high the view is, how much light there is without any lamp, and the number of lamps.
  float4 view;
  // Where each lamp is, how far it gets, and 1 when something throws a shadow in it. Then its color, and how strong it is.
  float4 at[16];
  float4 power[16];
};
// For each lamp, 1024 directions: where its light meets something, where it would come out behind it, how far it gets into
// it, and the number of the side that it hits.
[[vk::binding(1, 0)]] StructuredBuffer<float4> rays;
[[vk::binding(2, 0)]] SamplerState sharp;
[[vk::binding(0, 1)]] Texture2D sheet;

static const uint steps = 1024;

struct Dot
{
  float4 position : SV_Position;
  float2 place : TEXCOORD0;
  float2 at : TEXCOORD1;
  float4 color : TEXCOORD2;
};

Dot corner(uint i : SV_VertexID, float4 where : TEXCOORD0, float2 way : TEXCOORD1, float4 area : TEXCOORD2, float4 color : TEXCOORD3)
{
  float2 part = float2(i & 1, i >> 1);
  float2 from = (part - 0.5) * where.zw;
  Dot d;
  d.place = where.xy + float2(from.x * way.x - from.y * way.y, from.x * way.y + from.y * way.x);
  d.position = float4(d.place.x / view.x * 2 - 1, 1 - d.place.y / view.y * 2, 0.5, 1);
  d.at = lerp(area.xy, area.zw, part);
  d.color = color;
  return d;
}

float3 as_light(float3 c)
{
  return lerp(pow((c + 0.055) / 1.055, 2.4), c / 12.92, step(c, 0.04045));
}

float3 as_color(float3 c)
{
  c = saturate(c);
  return lerp(1.055 * pow(c, 1 / 2.4) - 0.055, c * 12.92, step(c, 0.0031308));
}

// How much of a light still gets as far as `d`, when it meets `hit`.
float beyond(float4 hit, float d)
{
  return d >= hit.y ? 0 : saturate(1 - (d - hit.x) / hit.z);
}

float reaches(uint lamp, float2 to, float d)
{
  float turn = (atan2(to.y, to.x) / 6.28318531 + 0.5) * steps - 0.5;
  float first = floor(turn);
  uint i = uint(first + steps);
  float4 a = rays[lamp * steps + i % steps];
  float4 b = rays[lamp * steps + (i + 1) % steps];
  float part = turn - first;
  // On a straight side, 1 / distance changes evenly from one direction to the next.
  if (a.w == b.w && a.w > 0)
    return beyond(float4(1 / lerp(1 / a.x, 1 / b.x, part), lerp(a.y, b.y, part), a.z, a.w), d);
  return lerp(beyond(a, d), beyond(b, d), part);
}

float4 dot(Dot p) : SV_Target
{
  float4 c = sheet.SampleLevel(sharp, p.at, 0);
  float3 light = view.z;
  for (uint i = 0; i < uint(view.w); i++)
  {
    float2 to = p.place - at[i].xy;
    float d = length(to);
    float fade = saturate(1 - d / at[i].z);
    fade *= fade;
    if (at[i].w > 0.5 && fade > 0)
      fade *= reaches(i, to, d);
    light += as_light(power[i].rgb) * power[i].a * fade;
  }
  return float4(as_color(as_light(c.rgb) * as_light(p.color.rgb) * light), c.a * p.color.a);
}
