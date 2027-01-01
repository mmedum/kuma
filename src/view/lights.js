"use strict";
// Draws the lights of the map with WebGL: the dark behind everything, the clouds, the links and the
// stars. It knows nothing of the mouse or the time: `stars.js` says what to draw, and how bright.

/* exported starLights */
/** `box` holds the signs whose colors the stars take, and `signOf` gives the sign of a kind. */
function starLights(gl, stars, box, signOf) {
  // The shapes and colors of the kinds, in the order of the signs in the style of the page.
  const SHAPES = 10;
  // How many bends a link has.
  const BENDS = 24;

  const HEAD = "#version 300 es\nprecision highp float;\n";
  const VIEW = `
uniform vec2 size, middle, eye;
uniform float zoom;
vec2 on(vec2 p) { return middle + (p - eye) * zoom; }
vec4 put(vec2 s) { return vec4(s.x / size.x * 2. - 1., 1. - s.y / size.y * 2., 0, 1); }
vec2 corner() { return vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2. - 1.; }
`;

  function program(vertex, fragment) {
    const made = gl.createProgram();
    for (const [type, text] of [
      [gl.VERTEX_SHADER, HEAD + VIEW + vertex],
      [gl.FRAGMENT_SHADER, HEAD + fragment],
    ]) {
      const shader = gl.createShader(type);
      gl.shaderSource(shader, text);
      gl.compileShader(shader);
      gl.attachShader(made, shader);
    }
    gl.linkProgram(made);
    if (!gl.getProgramParameter(made, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(made) || "no program");
    return made;
  }

  // The dark behind everything.
  const sky = program(
    "out vec2 p; void main() { p = corner(); gl_Position = vec4(p, 0, 1); }",
    `
uniform vec3 paper, edge;
in vec2 p;
out vec4 o;
float hash(vec2 v) { return fract(sin(dot(v, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
  vec3 c = mix(paper, edge, smoothstep(0., 1.25, length(p * vec2(1., .9))));
  o = vec4(c + (hash(gl_FragCoord.xy) - .5) / 255., 1);
}`,
  );
  // The glow around the stars of one cluster, which together make its cloud.
  const cloud = program(
    `
layout(location = 0) in vec2 at;
layout(location = 1) in vec4 look;
layout(location = 2) in vec4 tint;
uniform float wide;
out vec2 p;
out vec4 c;
void main() { p = corner(); c = vec4(tint.rgb, look.y); gl_Position = put(on(at) + p * wide); }`,
    `
in vec2 p;
in vec4 c;
uniform float strength;
out vec4 o;
float hash(vec2 v) { return fract(sin(dot(v, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
  float a = c.a * strength * pow(max(0., 1. - dot(p, p)), 2.2);
  if (a <= 0.) discard;
  a += (hash(gl_FragCoord.xy) - .5) / 300.;
  o = vec4(c.rgb * a, 0);
}`,
  );
  // The links: bent ribbons, on some of which a light runs.
  const ribbon = program(
    `
layout(location = 0) in vec4 ends;
layout(location = 1) in vec4 tint;
layout(location = 2) in vec4 run;
uniform float wide;
out vec4 c;
out vec4 r;
out float s, v;
vec2 bend(float t) {
  vec2 d = ends.zw - ends.xy;
  return mix(ends.xy, ends.zw, t) + vec2(-d.y, d.x) * .36 * t * (1. - t);
}
void main() {
  s = float(gl_VertexID >> 1) / ${BENDS}.;
  v = float(gl_VertexID & 1) * 2. - 1.;
  vec2 here = on(bend(s)), along = on(bend(s + .01)) - here;
  vec2 across = normalize(vec2(-along.y, along.x) + 1e-6);
  c = tint;
  r = run;
  gl_Position = put(here + across * v * (wide + 5.));
}`,
    `
in vec4 c;
in vec4 r;
in float s, v;
uniform float wide;
out vec4 o;
void main() {
  // r holds how far the link has grown, how far its light has run, and whether it waits.
  if (s > r.x) discard;
  float y = abs(v) * (wide + 5.);
  float line = 1. - smoothstep(wide * .5, wide * .5 + 1.1, y);
  if (r.z > .5 && fract(s * 16.) > .55) line = 0.;
  float x = (s - r.y) * 16.;
  float light = exp(-x * x) * exp(-y * y * .16) * min(1., r.y * 8.) * min(1., (1. - r.y) * 8.);
  if (r.x < 1.) light += exp(-(r.x - s) * 22.) * exp(-y * y * .12);
  light = min(1., light);
  vec3 hue = mix(c.rgb, vec3(1), light * .6);
  float a = max(line * c.a, light * min(1., c.a * 2. + .2));
  if (a < .004) discard;
  o = vec4(hue * a, a * .35);
}`,
  );
  // The stars: one shape for each kind, a dashed edge for what waits, and a ring for what is new.
  const star_ = program(
    `
layout(location = 0) in vec2 at;
layout(location = 1) in vec4 look;
layout(location = 2) in vec4 tint;
uniform float grow;
out vec2 q;
out vec3 c;
flat out float shape, r, waits;
out vec4 l;
void main() {
  r = max(.8, look.x * grow);
  shape = mod(tint.a, 16.);
  waits = step(16., tint.a);
  c = tint.rgb;
  l = look;
  // The ring of a star that is born grows past the light around the star.
  q = corner() * max(r * 4. + look.z * 26. + 6., look.z > 0. ? r + 33. - look.z * 22. : 0.);
  gl_Position = look.y < .01 ? vec4(2, 2, 0, 1) : put(on(at) + q);
}`,
    `
in vec2 q;
in vec3 c;
flat in float shape, r, waits;
in vec4 l;
uniform float glowing;
uniform vec3 paper;
out vec4 o;
float box(vec2 p, vec2 b) { vec2 d = abs(p) - b; return length(max(d, 0.)) + min(max(d.x, d.y), 0.); }
// How far a point is from the edge of the shape, in the order of the signs s0 to s9 of the style.
float edge(vec2 p) {
  vec2 m = abs(p);
  if (shape < .5) return max(m.x * .866 + m.y * .5, m.y) - r * .84;
  if (shape < 1.5) return (m.x + m.y - r * 1.05) * .707;
  if (shape < 2.5) { p.y -= r * .2; return max(m.x * .866 - p.y * .5, p.y) - r * .52; }
  if (shape < 3.5) return box(p, vec2(r * .48, r * .84));
  if (shape < 4.5) return length(p) - r * .86;
  if (shape < 5.5) return box(p, vec2(r * .74));
  if (shape < 6.5) { m -= r * vec2(.62, .84); return max(max(m.x, m.y), (p.x - p.y - r * 1.05) * .707); }
  if (shape < 7.5) return box(p, vec2(r * .84, r * .48));
  if (shape < 8.5) return max(max(m.x, m.y) - r * .84, (m.x + m.y) * .707 - r * .84);
  return length(p) - r * .86;
}
void main() {
  float away = length(q), d = edge(q);
  float cover = 1. - smoothstep(-.4, .8, d);
  vec3 hue = mix(c, vec3(1), .55 * exp(-away * away / (r * r * .35)));
  if (waits > .5) {
    float inside = 1. - smoothstep(-2.4, -1.4, d), dash = step(.38, fract(atan(q.y, q.x) * 1.6));
    hue = mix(c, paper, inside * .75);
    cover *= mix(dash, 1., inside);
  }
  float glow = exp(-away / (r * 1.15)) * .8 * glowing * smoothstep(1., .75, away / (r * 4. + 6. + l.z * 26.));
  // l.z runs from 1 to 0 while a star is born, and stays between them for a star that is new.
  if (l.z > 0.) glow += l.w * (1. - smoothstep(1., 2.6, abs(away - r - 7. - (1. - l.z) * 22.)));
  cover *= l.y;
  glow *= l.y;
  vec3 light = hue * cover + c * glow * (1. - cover);
  if (cover + glow < .004) discard;
  o = vec4(light, cover);
}`,
  );

  const buffers = { at: gl.createBuffer(), look: gl.createBuffer(), tint: gl.createBuffer(), glow: gl.createBuffer(), link: gl.createBuffer() };
  const spots = new Float32Array(stars.length * 2);
  const looks = new Float32Array(stars.length * 4);
  const tints = new Float32Array(stars.length * 4);
  const glows = new Float32Array(stars.length * 4);
  // The size of the window in the pixels of the page, the middle of the map in it, and the camera.
  let view = null;

  function use(made, values = {}) {
    gl.useProgram(made);
    const set = (name, ...value) => {
      const place = gl.getUniformLocation(made, name);
      if (place) gl["uniform" + value.length + "f"](place, ...value);
    };
    set("size", view.width, view.height);
    set("middle", ...view.middle);
    set("eye", view.eye.x, view.eye.y);
    set("zoom", view.eye.zoom);
    set("paper", 0.045, 0.06, 0.12);
    set("edge", 0.016, 0.02, 0.04);
    for (const [name, value] of Object.entries(values)) set(name, value);
  }

  function feed(buffer, place, numbers, values, stride = 0, offset = 0) {
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    if (values) gl.bufferData(gl.ARRAY_BUFFER, values, gl.DYNAMIC_DRAW);
    gl.enableVertexAttribArray(place);
    gl.vertexAttribPointer(place, numbers, gl.FLOAT, false, stride, offset);
    gl.vertexAttribDivisor(place, 1);
  }

  /** Reads the colors of the kinds from the style, so that a star looks like its sign. */
  function readColors() {
    const probe = document.createElement("i");
    box.append(probe);
    const colors = Array.from({ length: SHAPES }, (_, place) => {
      probe.className = "sign s" + place;
      const numbers = getComputedStyle(probe).backgroundColor.match(/[\d.]+/g) || [128, 128, 128];
      return numbers.slice(0, 3).map((number) => number / 255);
    });
    probe.remove();
    stars.forEach((star, at) => {
      const sign = signOf(star.item.kind);
      const color = star.isOwner ? [1, 0.93, 0.78] : colors[sign];
      tints.set([...color, (star.isOwner ? 9 : sign) + (star.waits ? 16 : 0)], at * 4);
      glows.set([...(star.cluster === null ? color : hue(star.cluster)), 1], at * 4);
    });
  }

  /** A color of its own for each cluster, as far as possible from the one before. */
  function hue(place) {
    const turn = (place * 137.5 + 205) % 360;
    const part = (n) => {
      const k = (n + turn / 30) % 12;
      return 0.6 - 0.34 * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    };
    return [part(0), part(8), part(4)];
  }

  /** Draws links of one width, each with its color, how far it has grown and where its light is. */
  function links(list, wide) {
    if (list.length === 0) return;
    const values = new Float32Array(list.length * 12);
    list.forEach((one, at) => {
      const { a, b } = one.link;
      values.set([a.x, a.y, b.x, b.y, ...one.color, one.alpha, one.grown ?? 1, one.run || 0, one.waits ? 1 : 0, 0], at * 12);
    });
    use(ribbon, { wide });
    feed(buffers.link, 0, 4, values, 48, 0);
    feed(buffers.link, 1, 4, null, 48, 16);
    feed(buffers.link, 2, 4, null, 48, 32);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, (BENDS + 1) * 2, list.length);
  }

  /** Starts a picture with the dark behind everything. */
  function begin(next) {
    view = next;
    gl.viewport(0, 0, gl.canvas.width, gl.canvas.height);
    gl.disable(gl.BLEND);
    for (const at of [0, 1, 2]) gl.disableVertexAttribArray(at);
    use(sky);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  }

  /** Draws the glow around the stars. It comes before `drawStars`, which uses its numbers again. */
  function clouds(values) {
    use(cloud, values);
    feed(buffers.at, 0, 2, spots);
    feed(buffers.look, 1, 4, looks);
    feed(buffers.glow, 2, 4, glows);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, stars.length);
  }

  function drawStars(values) {
    use(star_, values);
    feed(buffers.at, 0, 2);
    feed(buffers.look, 1, 4);
    feed(buffers.tint, 2, 4, tints);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, stars.length);
  }

  readColors();

  return {
    begin,
    clouds,
    links,
    drawStars,
    /** Says where a star stands, and its size, its brightness and its ring. */
    place(star, look) {
      spots.set([star.x, star.y], star.number * 2);
      looks.set(look, star.number * 4);
    },
    colorOf: (star) => tints.slice(star.number * 4, star.number * 4 + 3),
  };
}
