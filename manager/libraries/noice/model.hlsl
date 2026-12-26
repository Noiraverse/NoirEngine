// Models with the materials of glTF, for draw_model.
cbuffer Values : register(VALUES)
{
  // As in shader.hlsl.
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
  // Its color with alpha, and what it glows with. Below the last number of `glow`, nothing is there. It is -1 when that doesn't count.
  float4 color;
  float4 glow;
  // How much it is a metal, how rough, how deep its bumps are, and how much its own shadows count.
  float4 look;
  // Where the light comes from, and how strong it is.
  float4 light;
  // Whether alpha counts, whether light doesn't matter, and how much light from behind comes through.
  float4 kinds;
  // For each picture, how a place in the file becomes one on the picture. The last numbers say which of the two places counts, and what
  // happens outside of the picture: 0 repeats it, 1 goes on with its edge, and 2 is a mirror. With 4 more, dots stay sharp.
  float4 ways[12];
  // A clear coat on top: how much of it there is and how rough it is. Then how rough the sheen of cloth is, and 1 when `surface` has the color
  // of what is thrown back, and how smooth it is, as an older kind of material says it.
  float4 coat;
  // The sheen of cloth.
  float4 sheen;
  // What glass takes out of the light on its way through.
  float4 tint;
  // The color of what is thrown back by something that isn't a metal.
  float4 thrown_back;
};

Texture2D skin : register(t0, space2);
Texture2D surface : register(t1, space2);
Texture2D bumps : register(t2, space2);
Texture2D shadows : register(t3, space2);
Texture2D lamps : register(t4, space2);
Texture2D glass : register(t5, space2);
SamplerState smooth : register(s0, space2);

struct Corner
{
  float3 place : TEXCOORD0;
  float3 normal : TEXCOORD1;
  float2 at : TEXCOORD2;
  float2 second : TEXCOORD3;
  float4 color : TEXCOORD4;
  // Where this piece is in the model.
  float4 across : TEXCOORD5;
  float4 up : TEXCOORD6;
  float4 front : TEXCOORD7;
};

struct Dot
{
  float4 position : SV_Position;
  float3 place : TEXCOORD0;
  float3 normal : TEXCOORD1;
  float4 at : TEXCOORD2;
  float4 color : TEXCOORD3;
};

Dot vs(Corner c)
{
  Dot d;
  float3x4 piece = float3x4(c.across, c.up, c.front);
  float4 place = mul(spot, float4(mul(piece, float4(c.place, 1)), 1));
  d.position = mul(camera, float4(place.xyz, 1));
  d.place = place.xyz;
  // Directions turn with the sides, also when a piece is longer in one direction only.
  float3x3 m = (float3x3)piece;
  float3x3 sides = float3x3(cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1]));
  float mirror = dot(m[0], sides[0]) < 0 ? -1 : 1;
  d.normal = mul((float3x3)spot, mul(sides, c.normal) * mirror);
  d.at = float4(c.at, c.second);
  d.color = c.color;
  return d;
}

float4 picked(Texture2D from, int i, float4 at)
{
  float4 a = ways[i * 2];
  float4 b = ways[i * 2 + 1];
  float2 uv = a.w > 0 ? at.zw : at.xy;
  uv = float2(dot(a.xyz, float3(uv, 1)), dot(b.xyz, float3(uv, 1)));
  float2 x = ddx(uv);
  float2 y = ddy(uv);
  int how = (int)b.w;
  float2 count;
  from.GetDimensions(count.x, count.y);
  bool sharp = how >= 16;
  how %= 16;
  int2 each = int2(how % 4, how / 4);
  // The middle of the first and the last dot, so that the other side doesn't shine through.
  // Far away, the card takes a smaller picture, whose dots are larger.
  float larger = max(1, max(length(x * count), length(y * count)));
  float2 edge = min(0.5 * (sharp ? 1 : exp2(ceil(log2(larger)))) / count, 0.5);
  float2 inside = clamp(uv, edge, 1 - edge);
  float2 mirrored = clamp(1 - abs(frac(uv / 2) * 2 - 1), edge, 1 - edge);
  uv = each == 1 ? inside : each == 2 ? mirrored : uv;
  if (sharp)
  {
    uv = (floor(uv * count) + 0.5) / count;
    x = 0;
    y = 0;
  }
  return from.SampleGrad(smooth, uv, x, y);
}

// Files have colors as screens show them, and light adds up in another measure.
float3 as_light(float3 c)
{
  return c < 0.04045 ? c / 12.92 : pow(abs((c + 0.055) / 1.055), 2.4);
}

float3 as_shown(float3 c)
{
  return c < 0.0031308 ? c * 12.92 : 1.055 * pow(abs(c), 1 / 2.4) - 0.055;
}

// How bright the room around the model is in one direction. It has a light ceiling with two lamps, and a darker floor. On something
// rough, all of it runs together.
float3 room(float3 way, float rough)
{
  float wide = 0.05 + rough;
  float up = smoothstep(-wide, wide, way.y);
  float3 all = lerp(float3(0.30, 0.29, 0.28), float3(0.62, 0.65, 0.70), up);
  all = lerp(all, all * (0.75 + 0.5 * way.y), 1 - rough);
  float3 first = normalize(float3(0.6, 0.65, 0.55));
  float3 second = normalize(float3(-0.8, 0.35, 0.1));
  float sharp = 0.03 + rough * rough * 0.9;
  float less = 0.12 / (0.12 + rough * rough * 1.6);
  all += 2.6 * less * smoothstep(0.93 - sharp, 0.95 + sharp * 0.05, dot(way, first));
  all += 1.6 * less * smoothstep(0.90 - sharp, 0.93 + sharp * 0.05, dot(way, second));
  return all;
}

// What is brighter than a screen goes towards white without another hue: the neutral tone mapper of Khronos.
float3 on_screen(float3 c)
{
  float low = min(c.r, min(c.g, c.b));
  float less = low < 0.08 ? low - 6.25 * low * low : 0.04;
  c -= less;
  float most = max(c.r, max(c.g, c.b));
  float start = 0.8 - 0.04;
  if (most < start)
    return c;
  float d = 1 - start;
  float now = 1 - d * d / (most + d - start);
  c *= now / most;
  float gray = 1 - 1 / (0.15 * (most - now) + 1);
  return lerp(c, now.xxx, gray);
}

float4 ps(Dot p) : SV_Target
{
  // Colors in pictures are light already, because the card turns them into it.
  float4 base = picked(skin, 0, p.at) * color * p.color * float4(as_light(paint), 1);
  if (glow.w >= 0)
  {
    // As sharp as the dots of the window, because a piece is there or not.
    clip(base.a - glow.w);
  }
  float alpha = kinds.x > 0 ? base.a : 1;
  if (kinds.y > 0)
    return float4(as_shown(base.rgb), alpha);
  float3 to_eye = normalize(eye - p.place);
  float3 across = ddx(p.place);
  float3 along = ddy(p.place);
  float3 side = cross(along, across);
  side *= dot(side, to_eye) < 0 ? -1 : 1;
  float3 n = dot(p.normal, p.normal) > 0 ? normalize(p.normal) : normalize(side);
  // Seen from behind.
  n *= dot(n, side) < 0 ? -1 : 1;
  if (look.z != 0)
  {
    float2 uv = ways[4].w > 0 ? p.at.zw : p.at.xy;
    uv = float2(dot(ways[4].xyz, float3(uv, 1)), dot(ways[5].xyz, float3(uv, 1)));
    float2 x = ddx(uv);
    float2 y = ddy(uv);
    // The ways in which the picture goes along the side.
    float3 a = cross(along, n);
    float3 b = cross(n, across);
    float3 right = a * x.x + b * y.x;
    float3 lower = a * x.y + b * y.y;
    float most = max(dot(right, right), dot(lower, lower));
    if (most > 0)
    {
      float turned = dot(cross(across, along), n) < 0 ? -1 : 1;
      float3 bump = picked(bumps, 2, p.at).xyz * 2 - 1;
      bump.xy *= look.z;
      float even = turned / sqrt(most);
      n = normalize(right * even * bump.x - lower * even * bump.y + n * bump.z);
    }
  }
  float4 what = picked(surface, 1, p.at);
  float metal = saturate(look.x * what.b);
  float rough = clamp(look.y * what.g, 0.045, 1);
  float3 mirror = lerp(0.04 * thrown_back.rgb * thrown_back.w, base.rgb, metal);
  if (coat.w > 0)
  {
    metal = 0;
    rough = clamp(1 - look.y * what.a, 0.045, 1);
    mirror = thrown_back.rgb * what.rgb;
  }
  float shadow = lerp(1, picked(shadows, 3, p.at).r, look.w);
  float3 flat = base.rgb * (1 - metal);
  float seen = saturate(dot(n, to_eye)) + 0.0001;

  // The room. How much of it a side throws back is Karis' formula for the table that others keep in a picture.
  float4 r = rough * float4(-1, -0.0275, -0.572, 0.022) + float4(1, 0.0425, 1.04, -0.04);
  float a004 = min(r.x * r.x, exp2(-9.28 * seen)) * r.x + r.y;
  float2 ab = float2(-1.04, 1.04) * a004 + r.zw;
  float3 thrown = mirror * ab.x + ab.y;
  float3 out_of = flat * room(n, 1) * shadow;
  float3 shine = thrown * room(reflect(-to_eye, n), rough) * shadow;

  // The light.
  float3 to_light = light.xyz;
  float3 between = normalize(to_light + to_eye);
  float falls = saturate(dot(n, to_light));
  float meets = saturate(dot(n, between));
  float a2 = pow(rough, 4);
  float d = meets * meets * (a2 - 1) + 1;
  float spread = a2 / (3.14159265 * d * d);
  float hides = 0.5 / (falls * sqrt(seen * seen * (1 - a2) + a2) + seen * sqrt(falls * falls * (1 - a2) + a2) + 0.00001);
  float3 edge = mirror + (1 - mirror) * pow(1 - saturate(dot(to_eye, between)), 5);
  out_of += flat * (1 - edge) * falls * light.w / 3.14159265;
  shine += spread * hides * edge * falls * light.w;

  float3 own = glow.rgb * picked(lamps, 4, p.at).rgb;
  // Cloth has little hairs that catch the light where one looks along it.
  shine += sheen.rgb * pow(saturate(1 - seen), lerp(4, 1.2, coat.z)) * (room(n, 1) * shadow + falls * light.w / 3.14159265) * 0.8;
  if (coat.x > 0)
  {
    // The coat lies smooth over the bumps.
    float3 whole = dot(p.normal, p.normal) > 0 ? normalize(p.normal) : n;
    whole *= dot(whole, n) < 0 ? -1 : 1;
    float back = coat.x * (0.04 + 0.96 * pow(1 - saturate(dot(whole, to_eye)), 5));
    out_of *= 1 - back;
    shine = shine * (1 - back) + back * room(reflect(-to_eye, whole), coat.y) * shadow;
  }
  // Glass: what it throws back is there, and the rest shows what is behind it.
  if (kinds.z > 0)
  {
    float clear = kinds.z * picked(glass, 5, p.at).r * (1 - metal);
    // Colored glass glows a little in its color, because what is behind it can't change its color here.
    float3 through = tint.rgb * base.rgb;
    float dark = clear * (1 - min(through.r, min(through.g, through.b))) * 0.85;
    out_of = out_of * (1 - clear) + dark * through * room(-to_eye, 1) * 1.3;
    float solid = saturate(max(alpha * (1 - clear * (1 - dark)), max(shine.r, max(shine.g, shine.b))));
    return float4(as_shown(on_screen((out_of + shine + own) / max(solid, 0.001))), solid);
  }
  return float4(as_shown(on_screen(out_of + shine + own)), alpha);
}
