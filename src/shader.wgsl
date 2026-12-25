struct V {
  @location(0) pos: vec3f, @location(1) uv: vec2f, @location(2) world: vec2f, @location(3) local: vec2f, @location(4) half: vec2f,
  @location(5) color: vec4f, @location(6) clip: vec4f, @location(7) feather: vec4f, @location(8) prm: vec4f,
}
struct F {
  @builtin(position) p: vec4f,
  @location(0) uv: vec2f, @location(1) world: vec2f, @location(2) local: vec2f, @location(3) @interpolate(flat) half: vec2f,
  @location(4) color: vec4f, @location(5) @interpolate(flat) clip: vec4f, @location(6) @interpolate(flat) feather: vec4f, @location(7) @interpolate(flat) prm: vec4f,
}
@vertex fn vs(v: V) -> F {
  var o: F;
  o.p = vec4f(v.pos.xy, 0.0, v.pos.z);
  o.uv = v.uv; o.world = v.world; o.local = v.local; o.half = v.half; o.color = v.color; o.clip = v.clip; o.feather = v.feather; o.prm = v.prm;
  return o;
}
@group(0) @binding(0) var t0: texture_2d<f32>;
@group(0) @binding(1) var s0: sampler;
@group(0) @binding(2) var t1: texture_2d<f32>;
@group(0) @binding(3) var t2: texture_2d<f32>;

fn cut(f: F) -> f32 {
  let d = vec4f(f.world - f.clip.xy, f.clip.zw - f.world);
  let e = clamp(d / max(f.feather, vec4f(0.35)) + select(vec4f(0.0), vec4f(0.5), f.feather < vec4f(0.35)), vec4f(0.0), vec4f(1.0));
  return e.x * e.y * e.z * e.w;
}
fn box(p: vec2f, h: vec2f, r: f32) -> f32 {
  let rr = min(r, min(h.x, h.y));
  let q = abs(p) - h + rr;
  return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}
@fragment fn fs_quad(f: F) -> @location(0) vec4f {
  let tex = textureSample(t0, s0, f.uv);
  let d = box(f.local, f.half, f.prm.y);
  let aa = max(fwidth(d), 0.0001);
  var c = f.color;
  let k = i32(f.prm.x + 0.5);
  if k == 0 { c.a *= clamp(0.5 - d / aa, 0.0, 1.0); }
  else if k == 1 || k == 5 {
    var t = tex;
    if k == 5 { t = vec4f(mix(t.rgb, vec3f(dot(t.rgb, vec3f(0.3, 0.59, 0.11))), f.prm.w), t.a); }
    c *= t;
    if f.prm.y > 0.0 { c.a *= clamp(0.5 - d / aa, 0.0, 1.0); }
  }
  else if k == 2 { c.a *= tex.r; }
  else if k == 3 { let x = clamp(1.0 - d / f.prm.z, 0.0, 1.0); c.a *= x * x; }
  else { let e = abs(d + f.prm.z * 0.5) - f.prm.z * 0.5; c.a *= clamp(0.5 - e / aa, 0.0, 1.0); }
  c.a *= cut(f);
  return c;
}

// Vloeiend tussen de kleurpunten (kubisch, vier keer kijken).
fn soft(uv: vec2f) -> vec3f {
  let n = vec2f(96.0, 54.0);
  let p = clamp(uv, vec2f(0.0), vec2f(1.0)) * n - 0.5;
  let i = floor(p); let f = p - i;
  let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
  let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
  let w3 = f * f * f / 6.0;
  let w2 = 1.0 - w0 - w1 - w3;
  let g0 = w0 + w1; let g1 = w2 + w3;
  let a = (i - 0.5 + w1 / g0) / n + 0.0; let b = (i + 1.5 + w3 / g1) / n;
  return (textureSampleLevel(t0, s0, vec2f(a.x, a.y), 0.0).rgb * g0.x + textureSampleLevel(t0, s0, vec2f(b.x, a.y), 0.0).rgb * g1.x) * g0.y
       + (textureSampleLevel(t0, s0, vec2f(a.x, b.y), 0.0).rgb * g0.x + textureSampleLevel(t0, s0, vec2f(b.x, b.y), 0.0).rgb * g1.x) * g1.y;
}
fn ray(p: vec2f, o: vec2f, ang: f32, w: f32, len: f32) -> f32 {
  let d = p - o; let dir = vec2f(cos(ang), -sin(ang));
  let along = dot(d, dir); let side = dot(d, vec2f(-dir.y, dir.x));
  let s = side / (w * (0.25 + max(along, 0.0)));
  // Scherpe kant links, uitwaaierend naar rechts.
  let edge = smoothstep(-0.12, 0.0, s) * exp(-max(s, 0.0) * 2.2);
  return edge * smoothstep(0.0, 0.05, along) * exp(-max(along, 0.0) / len);
}
@fragment fn fs_bg(f: F) -> @location(0) vec4f {
  let t = f.prm.w;
  let uv = f.uv;
  // Het licht golft langzaam.
  let flow = vec2f(sin(t * 0.21 + uv.y * 3.1) * 0.012 + sin(t * 0.13 + uv.x * 2.0) * 0.010, sin(t * 0.17 + uv.x * 4.0) * 0.010 + cos(t * 0.11 + uv.x * 7.0) * 0.004);
  var c = soft(uv + flow * smoothstep(0.0, 0.25, uv.x));
  let a = f.half.x / f.half.y;
  let p = vec2f(uv.x * a, uv.y); let o = vec2f((0.862 + sin(t * 0.13) * 0.012) * a, 0.83 + sin(t * 0.19) * 0.008);
  let glow = exp(-length((p - o) * vec2f(1.0, 1.6)) * 9.0) * (0.55 + 0.45 * sin(t * 0.37));
  var l = ray(p, o, 1.18 + sin(t * 0.09) * 0.07, 0.16, 0.45) * (0.5 + 0.5 * sin(t * 0.31)) * 0.10;
  l += ray(p, o, 1.45 + sin(t * 0.07 + 2.0) * 0.12, 0.10, 0.25) * (0.5 + 0.5 * sin(t * 0.23 + 1.7)) * 0.07;
  l += ray(p, vec2f(0.585 * a + sin(t * 0.05) * 0.1, 0.98), 2.02 + sin(t * 0.08) * 0.06, 0.12, 0.22) * (0.5 + 0.5 * sin(t * 0.19 + 4.0)) * 0.06;
  // Een streep licht langs de golf onderin.
  let wave = 0.735 + 0.09 * uv.x * uv.x + sin(uv.x * 5.0 + t * 0.16) * 0.008;
  let band = smoothstep(-0.10, 0.0, uv.y - wave) * smoothstep(0.012, 0.0, uv.y - wave);
  l += band * 0.035 * (0.6 + 0.4 * sin(t * 0.27 + uv.x * 3.0)) * smoothstep(0.0, 0.5, uv.x);
  c += vec3f(0.35, 0.85, 1.0) * l + vec3f(0.10, 0.45, 0.42) * max(glow, 0.0) * 0.28;
  let n = fract(sin(dot(f.p.xy, vec2f(12.9898, 78.233))) * 43758.5453) - 0.5;
  return vec4f(c * f.color.r + n / 255.0, f.color.a);
}
@fragment fn fs_video(f: F) -> @location(0) vec4f {
  let full = f.prm.x > 1.5;
  let nv = f.prm.x - select(0.0, 2.0, full) > 0.5;
  var y = textureSample(t0, s0, f.uv).r;
  let a = textureSample(t1, s0, f.uv);
  let b = textureSample(t2, s0, f.uv);
  var uv = select(vec2f(a.r, b.r), a.rg, nv) - 0.5019608;
  if !full { y = (y - 0.0627451) * 1.1643836; uv *= 1.1383929; }
  var c: vec3f;
  if f.prm.w > 1.5 { c = vec3f(y + 1.4746 * uv.y, y - 0.16455 * uv.x - 0.57135 * uv.y, y + 1.8814 * uv.x); }
  else if f.prm.w > 0.5 { c = vec3f(y + 1.5748 * uv.y, y - 0.18733 * uv.x - 0.46812 * uv.y, y + 1.8556 * uv.x); }
  else { c = vec3f(y + 1.402 * uv.y, y - 0.34414 * uv.x - 0.71414 * uv.y, y + 1.772 * uv.x); }
  return vec4f(clamp(c, vec3f(0.0), vec3f(1.0)) * f.color.rgb, f.color.a * cut(f));
}
