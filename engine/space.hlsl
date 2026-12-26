// Draws 3D scenes for game_space.na: shapes in the light of the sun and of up to eight lamps, their shadows, the sky, glow, and
// what a screen shows of all that. After a change, glslangValidator makes the .spv files again:
//   for n in vert:shape frag:lit vert:far vert:figure frag:figure_lit frag:figure_solid vert:far_figure vert:far_cut frag:cut vert:whole frag:sky frag:bright frag:blur_x frag:blur_y frag:shown; do
//     glslangValidator -D -V --target-env vulkan1.1 -S ${n%:*} -e ${n#*:} -o space-${n#*:}.spv space.hlsl; done
struct Lamp
{
  // Where it is, and how far it gets.
  float4 at;
  // Its light, and the cosine of the outer angle of a spot, or less than -1 when it shines everywhere.
  float4 color;
  // Where a spot shines, and the cosine of the angle where it begins to fade.
  float4 way;
  // The first of its views in `lamp_views`, or less than 0 without shadows, and how large a dot of its shadows is after 1 meter.
  float4 shadow;
};

[[vk::binding(0, 0)]] cbuffer Values
{
  column_major float4x4 camera;
  column_major float4x4 from_screen;
  // The way to the sun, and how much light there is without it. Then its light.
  float4 to_sun;
  float4 sun;
  // Where the camera is, and how many lamps there are.
  float4 eye;
  // How far from the camera each view of the sun gets, and 1 when it throws shadows. Then how large a dot of each is.
  float4 splits;
  float4 texel;
  // The colors of the sky, and 1 when there is one.
  float4 top;
  float4 horizon;
  float4 ground;
  // The light of the sky from all sides, as nine numbers for each color.
  float4 around[9];
  column_major float4x4 sun_views[3];
  Lamp lamps[8];
  column_major float4x4 lamp_views[16];
};
[[vk::binding(1, 0)]] Texture2DArray sun_far;
[[vk::binding(2, 0)]] Texture2DArray lamp_far;
[[vk::binding(3, 0)]] SamplerComparisonState shadow;

// For the depth of one view.
[[vk::binding(0, 0)]] cbuffer View
{
  column_major float4x4 view;
};

// For what comes after the scene: how bright it is, how much it glows, from where on, and 1 when all this counts.
[[vk::binding(0, 0)]] cbuffer After
{
  float4 after;
};
[[vk::binding(1, 0)]] Texture2D seen;
[[vk::binding(2, 0)]] Texture2D glow;
[[vk::binding(3, 0)]] SamplerState even;

static const float pi = 3.14159265;

struct Corner
{
  float3 place : TEXCOORD0;
  float3 normal : TEXCOORD1;
  // The same for all corners of a thing: where it is, its size, its turns in radians, its color, how much it is a metal and how
  // rough, and 1 when light falls on it.
  float3 at : TEXCOORD2;
  float3 size : TEXCOORD3;
  float3 turn : TEXCOORD4;
  float4 color : TEXCOORD5;
  float2 made_of : TEXCOORD6;
  float in_light : TEXCOORD7;
};

struct Dot
{
  float4 position : SV_Position;
  float3 place : TEXCOORD0;
  float3 normal : TEXCOORD1;
  float4 color : TEXCOORD2;
  float3 made_of : TEXCOORD3;
};

// Turned around z, then around x, then around y.
float3 turned(float3 p, float3 turn)
{
  float3 s = sin(turn);
  float3 c = cos(turn);
  p = float3(p.x * c.z - p.y * s.z, p.x * s.z + p.y * c.z, p.z);
  p = float3(p.x, p.y * c.y - p.z * s.y, p.y * s.y + p.z * c.y);
  return float3(p.x * c.x + p.z * s.x, p.y, p.z * c.x - p.x * s.x);
}

float3 as_light(float3 c)
{
  return lerp(pow(abs((c + 0.055) / 1.055), 2.4), c / 12.92, step(c, 0.04045));
}

float3 as_shown(float3 c)
{
  return lerp(1.055 * pow(abs(c), 1 / 2.4) - 0.055, c * 12.92, step(c, 0.0031308));
}

Dot shape(Corner c)
{
  Dot d;
  d.place = turned(c.place * c.size, c.turn) + c.at;
  d.position = mul(camera, float4(d.place, 1));
  // The two other sizes and not one divided by its own, so that something flat works too.
  float mirror = c.size.x * c.size.y * c.size.z < 0 ? -1 : 1;
  d.normal = turned(c.normal * c.size.yzx * c.size.zxy, c.turn) * mirror;
  d.color = float4(as_light(c.color.rgb), c.color.a);
  d.made_of = float3(c.made_of, c.in_light);
  return d;
}

float4 far(Corner c) : SV_Position
{
  return mul(view, float4(turned(c.place * c.size, c.turn) + c.at, 1));
}

float3 sky_at(float3 way)
{
  if (way.y >= 0)
    return lerp(horizon.rgb, top.rgb, sqrt(way.y));
  return lerp(horizon.rgb, ground.rgb, sqrt(-way.y));
}

// The light of the sky on something white that looks this way.
float3 sky_light(float3 n)
{
  if (top.w < 0.5)
    return 1;
  float3 all = around[0].rgb * 0.282095;
  all += around[1].rgb * 0.488603 * n.y;
  all += around[2].rgb * 0.488603 * n.z;
  all += around[3].rgb * 0.488603 * n.x;
  all += around[4].rgb * 1.092548 * n.x * n.y;
  all += around[5].rgb * 1.092548 * n.y * n.z;
  all += around[6].rgb * 0.315392 * (3 * n.z * n.z - 1);
  all += around[7].rgb * 1.092548 * n.x * n.z;
  all += around[8].rgb * 0.546274 * (n.x * n.x - n.y * n.y);
  return max(all, 0);
}

// 1 where the sun gets to, 0 in a shadow.
float sun_gets_to(float3 place, float3 n)
{
  float away = distance(place, eye.xyz);
  if (splits.w < 0.5 || away > splits.z)
    return 1;
  int i = away > splits.y ? 2 : away > splits.x ? 1 : 0;
  // From one and a half dots above, so that a side throws no shadow on itself.
  float4 p = mul(sun_views[i], float4(place + n * texel[i] * 1.5, 1));
  return sun_far.SampleCmpLevelZero(shadow, float3(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5, i), p.z - 0.001);
}

float lamp_gets_to(Lamp lamp, float3 place, float3 n, float3 way, float away)
{
  if (lamp.shadow.x < 0)
    return 1;
  float3 at = place + (n * 1.5 + way) * away * lamp.shadow.y;
  int i = (int)lamp.shadow.x;
  if (lamp.color.w < -1)
  {
    // To the right, left, up, down, back and front.
    float3 v = at - lamp.at.xyz;
    float3 a = abs(v);
    if (a.x >= a.y && a.x >= a.z)
      i += v.x < 0 ? 1 : 0;
    else if (a.y >= a.z)
      i += v.y < 0 ? 3 : 2;
    else
      i += v.z < 0 ? 5 : 4;
  }
  float4 p = mul(lamp_views[i], float4(at, 1));
  return lamp_far.SampleCmpLevelZero(shadow, float3(0.5 + 0.5 * p.x / p.w, 0.5 - 0.5 * p.y / p.w, i), p.z / p.w);
}

// What comes back from a side: pi times what appendix B of glTF 2.0 says, so something white and rough gives back 1.
float3 given_back(float3 n, float3 v, float3 l, float3 straight, float3 inside, float a)
{
  float n_l = max(dot(n, l), 0);
  if (n_l <= 0)
    return 0;
  float3 h = normalize(l + v);
  float n_v = max(dot(n, v), 0.0001);
  float n_h = max(dot(n, h), 0);
  float v_h = max(dot(v, h), 0);
  float3 f = straight + (1 - straight) * pow(1 - v_h, 5);
  float a2 = a * a;
  float k = n_h * n_h * (a2 - 1) + 1;
  float d = a2 / (pi * k * k);
  float hidden = 0.5 / max(n_l * sqrt(n_v * n_v * (1 - a2) + a2) + n_v * sqrt(n_l * n_l * (1 - a2) + a2), 0.000001);
  return ((1 - f) * inside + pi * f * d * hidden) * n_l;
}

float4 lit(Dot p) : SV_Target
{
  if (p.made_of.z < 0.5)
    return p.color;
  float3 n = normalize(p.normal);
  float3 v = normalize(eye.xyz - p.place);
  float metal = saturate(p.made_of.x);
  float rough = clamp(p.made_of.y, 0.03, 1);
  float a = rough * rough;
  float3 straight = lerp(0.04, p.color.rgb, metal);
  float3 inside = p.color.rgb * (1 - metal);
  float3 color = given_back(n, v, to_sun.xyz, straight, inside, a) * sun.rgb;
  if (any(color > 0))
    color *= (1 - to_sun.w) * sun_gets_to(p.place, n);
  for (int i = 0; i < (int)eye.w; i++)
  {
    Lamp lamp = lamps[i];
    float3 way = lamp.at.xyz - p.place;
    float away = length(way);
    way /= max(away, 0.0001);
    float fade = saturate(1 - away / lamp.at.w);
    float cone = lamp.color.w < -1 ? 1 : smoothstep(lamp.color.w, lamp.way.w, dot(-way, lamp.way.xyz));
    float3 more = given_back(n, v, way, straight, inside, a) * lamp.color.rgb * fade * fade * cone;
    if (any(more > 0))
      color += more * lamp_gets_to(lamp, p.place, n, way, away);
  }
  // The sky from all sides, and what a smooth side shows of it.
  float3 r = reflect(-v, n);
  float3 mirrored = top.w > 0.5 ? lerp(sky_at(r), sky_light(r), rough) : 1;
  float3 flat_f = straight + (max(1 - rough, straight) - straight) * pow(1 - max(dot(n, v), 0), 5);
  color += (inside * sky_light(n) + flat_f * mirrored) * to_sun.w;
  return float4(color, p.color.a);
}

// Models from files.

// What a part of a model is made of: its color as light, the light that it gives off, and the alpha below which nothing is there.
[[vk::binding(0, 1)]] cbuffer Stuff
{
  float4 stuff_color;
  float3 stuff_glow;
  float stuff_cut;
};
[[vk::binding(1, 1)]] Texture2D stuff_picture;
[[vk::binding(2, 1)]] SamplerState stuff_reader;

struct FigureCorner
{
  [[vk::location(0)]] float3 place : TEXCOORD0;
  [[vk::location(1)]] float3 normal : TEXCOORD1;
  // As in `Corner`.
  [[vk::location(2)]] float3 at : TEXCOORD2;
  [[vk::location(3)]] float3 size : TEXCOORD3;
  [[vk::location(4)]] float3 turn : TEXCOORD4;
  [[vk::location(5)]] float4 color : TEXCOORD5;
  [[vk::location(6)]] float2 made_of : TEXCOORD6;
  [[vk::location(7)]] float in_light : TEXCOORD7;
  // Where it is on the picture, and its own color as light.
  [[vk::location(8)]] float2 on_picture : TEXCOORD8;
  [[vk::location(9)]] float4 paint : TEXCOORD9;
};

struct FigureDot
{
  float4 position : SV_Position;
  float3 place : TEXCOORD0;
  float3 normal : TEXCOORD1;
  float4 color : TEXCOORD2;
  float3 made_of : TEXCOORD3;
  float2 on_picture : TEXCOORD4;
  float mirror : TEXCOORD5;
};

FigureDot figure(FigureCorner c)
{
  FigureDot d;
  d.place = turned(c.place * c.size, c.turn) + c.at;
  d.position = mul(camera, float4(d.place, 1));
  d.mirror = c.size.x * c.size.y * c.size.z < 0 ? -1 : 1;
  d.normal = turned(c.normal * c.size.yzx * c.size.zxy, c.turn) * d.mirror;
  d.color = float4(as_light(c.color.rgb), c.color.a) * stuff_color * c.paint;
  d.made_of = float3(c.made_of, c.in_light);
  d.on_picture = c.on_picture;
  return d;
}

float4 figure_lit(FigureDot p, bool front : SV_IsFrontFace) : SV_Target
{
  float4 color = p.color * stuff_picture.Sample(stuff_reader, p.on_picture);
  if (color.a < stuff_cut)
    discard;
  Dot d;
  d.position = p.position;
  d.place = p.place;
  // The back of something with two fronts looks the other way.
  d.normal = p.normal * ((front ? 1 : -1) * p.mirror);
  d.color = color;
  d.made_of = p.made_of;
  float4 light = lit(d);
  return float4(light.rgb + stuff_glow, light.a);
}

// The same for what nobody can look through, whatever the alpha of its picture says.
float4 figure_solid(FigureDot p, bool front : SV_IsFrontFace) : SV_Target
{
  return float4(figure_lit(p, front).rgb, 1);
}

float4 far_figure(FigureCorner c) : SV_Position
{
  return mul(view, float4(turned(c.place * c.size, c.turn) + c.at, 1));
}

// The shadow of something with holes, such as leaves.
struct CutDot
{
  float4 position : SV_Position;
  float2 on_picture : TEXCOORD0;
  float alpha : TEXCOORD1;
};

CutDot far_cut(FigureCorner c)
{
  CutDot d;
  d.position = mul(view, float4(turned(c.place * c.size, c.turn) + c.at, 1));
  d.on_picture = c.on_picture;
  d.alpha = c.color.a * stuff_color.a * c.paint.a;
  return d;
}

void cut(CutDot p)
{
  if (p.alpha * stuff_picture.Sample(stuff_reader, p.on_picture).a < stuff_cut)
    discard;
}

struct Whole
{
  float4 position : SV_Position;
  float2 at : TEXCOORD0;
};

// One triangle over all of the picture.
Whole whole(uint i : SV_VertexID)
{
  Whole w;
  w.at = float2((i << 1) & 2, i & 2);
  w.position = float4(w.at * float2(2, -2) + float2(-1, 1), 1, 1);
  return w;
}

float4 sky(Whole w) : SV_Target
{
  float2 at = w.at * float2(2, -2) + float2(-1, 1);
  float4 from = mul(from_screen, float4(at, 0, 1));
  float4 to = mul(from_screen, float4(at, 1, 1));
  return float4(sky_at(normalize(to.xyz / to.w - from.xyz / from.w)), 1);
}

// What is brighter than that number, in a picture with a quarter of the width and height.
float4 bright(Whole w) : SV_Target
{
  float2 count;
  seen.GetDimensions(count.x, count.y);
  float3 all = 0;
  for (int i = 0; i < 4; i++)
    all += seen.SampleLevel(even, w.at + (float2(i & 1, i >> 1) * 2 - 1) / count, 0).rgb;
  return float4(max(all / 4 - after.z, 0), 1);
}

float4 blurred(float2 at, float2 way)
{
  static const float parts[5] = { 0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216 };
  float2 count;
  seen.GetDimensions(count.x, count.y);
  float3 all = seen.SampleLevel(even, at, 0).rgb * parts[0];
  for (int i = 1; i < 5; i++)
  {
    float2 off = way * i / count;
    all += (seen.SampleLevel(even, at + off, 0).rgb + seen.SampleLevel(even, at - off, 0).rgb) * parts[i];
  }
  return float4(all, 1);
}

float4 blur_x(Whole w) : SV_Target
{
  return blurred(w.at, float2(1, 0));
}

float4 blur_y(Whole w) : SV_Target
{
  return blurred(w.at, float2(0, 1));
}

float4 shown(Whole w) : SV_Target
{
  float3 c = seen.SampleLevel(even, w.at, 0).rgb;
  if (after.w > 0.5)
  {
    // The curve of ACES for films, as Narkowicz wrote it down.
    float3 x = (c + glow.SampleLevel(even, w.at, 0).rgb * after.y) * after.x;
    c = x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14);
  }
  return float4(as_shown(saturate(c)), 1);
}
