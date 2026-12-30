"use strict";
// Draws the map of the store: the owner in the middle, a star for each item, the clusters and the
// links. `kuma view` gives every place, and this script only draws them and says which star the mouse
// is on. It uses WebGL for the lights and a flat canvas above them for the names.

/* exported starMap */
function starMap(data, options) {
  // The shapes and colors of the kinds, in the order of the signs in the style of the page.
  const SHAPES = 10;
  // How many bends a link has, and how many names show at most.
  const BENDS = 24;
  const NAMES = 140;
  // How long a name takes to come or go, and a light to run along a link, in milliseconds.
  const FADE = 300;
  const RUN = 1300;
  // How long a light of the resting map takes along its link, and when the next one starts.
  const SOFT = 2200;
  const NEXT = 1100;
  // The most links that a zoomed picture draws besides the strongest ones.
  const LINKS = 3000;

  const back = document.createElement("canvas");
  const front = document.createElement("canvas");
  const gl = back.getContext("webgl2", { antialias: true, alpha: false });
  if (!gl) return null;
  const ink = front.getContext("2d");
  back.setAttribute("aria-hidden", "true");
  front.setAttribute("aria-hidden", "true");
  options.box.append(back, front);

  // ---- The stars and the links between them ----

  const core = data.items.findIndex((item) => item.kind === "core");
  const stars = [];
  const starOf = new Map();
  data.items.forEach((item, at) => {
    if (!item.place && at !== core) return;
    const isOwner = at === core;
    const star = {
      at,
      item,
      isOwner,
      number: stars.length,
      name: item.title || item.path,
      word: item.word || "",
      isNear: isOwner || item.near,
      // Whether its name shows, where it stands beside the star, and how much of it is there.
      named: false,
      side: 0,
      ink: 0,
      x: isOwner ? 0 : item.place.x,
      y: isOwner ? 0 : item.place.y,
      cluster: item.place?.cluster ?? null,
      created: item.created,
      links: 0,
      // How bright it is, and how bright it becomes.
      light: 1,
      aim: 1,
      // When it was born in the running history, in milliseconds.
      born: -Infinity,
    };
    starOf.set(at, star);
    stars.push(star);
  });
  // A store without a page for its owner still has a middle.
  const owner = stars.find((star) => star.isOwner) || null;

  const joined = new Map();
  for (const link of data.links) {
    const [a, b] = [starOf.get(link.from), starOf.get(link.to)];
    if (!a || !b || a === b) continue;
    const key = Math.min(a.number, b.number) * stars.length + Math.max(a.number, b.number);
    joined.set(key, [a, b]);
  }
  if (owner) {
    for (const star of stars) {
      if (star.isNear && star !== owner) joined.set(owner.number * stars.length + star.number, [owner, star]);
    }
  }
  const links = [...joined.values()].map(([a, b]) => ({ a, b, ofOwner: a.isOwner || b.isOwner, isMain: true }));
  for (const link of links) {
    link.a.links += 1;
    link.b.links += 1;
  }
  // A person with three names or more goes by the first one, unless somebody else has it too.
  const firsts = stars.filter((star) => star.item.word).map((star) => star.name.split(" ")[0]);
  for (const star of stars) {
    const parts = star.name.split(" ");
    const isAlone = firsts.filter((first) => first === parts[0]).length === 1;
    star.short = star.item.word && parts.length > 2 && isAlone ? parts[0] : star.name;
  }
  const ranked = [...stars].sort((a, b) => b.isOwner - a.isOwner || b.links - a.links);
  // With many links, only the best ones between two clusters show until somebody comes closer.
  if (links.length > 600) {
    const between = new Map();
    for (const link of [...links].sort((p, q) => q.a.links + q.b.links - p.a.links - p.b.links)) {
      if (link.ofOwner) continue;
      const pair = [link.a.cluster ?? "", link.b.cluster ?? ""].sort().join(" ");
      const count = (between.get(pair) || 0) + 1;
      between.set(pair, count);
      link.isMain = link.a.cluster !== link.b.cluster && count === 1;
    }
  }
  for (const star of stars) star.size = star.isOwner ? 17 : 6.2 + Math.min(8, Math.sqrt(star.links) * 1.5);
  const clusters = data.clusters.map((cluster, at) => {
    const [x, y, width, height] = cluster.area;
    const lines = cluster.name.split(" · ").map((line) => cut(line, 28).toLocaleUpperCase());
    return { at, name: cluster.name, x, y, width, height, lines, nameAt: cluster.name_at, named: false, ink: 0, long: 0, from: 0 };
  });
  const half = stars.concat(clusters).reduce(
    (most, one) => [
      Math.max(most[0], Math.abs(one.x) + (one.width || 60)),
      Math.max(most[1], Math.abs(one.y) + (one.height || 60)),
    ],
    [360, 240],
  );

  // ---- The camera: the middle of the picture, and how many pixels one step of the map takes ----

  // The part of the window that the map can use, without the panel and the lines above.
  let [width, height, ratio] = [0, 0, 1];
  const eye = { x: 0, y: 0, zoom: 1 };
  const goal = { x: 0, y: 0, zoom: 1 };
  const room = { left: 0, right: 0, top: 0, bottom: 0 };
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  let isCalm = false;
  let [over, marked, chosen, history] = [null, null, null, null];
  // The cluster that is open, the one under the mouse, and the flight of the camera.
  let [opened, pointed, flight] = [null, null, null];
  let [frame, frames, last, now, spent] = [0, 0, 0, 0, 0];
  // When the mouse came to its star, and when the names got their places.
  let [since, placed] = [0, -Infinity];
  // The links on which a light runs while the map rests, each with its start.
  let soft = [];
  // Whether the names have to be written again.
  let isStale = true;
  // Whether the names on the canvas are the ones that have to show.
  let isWritten = false;
  let colors = [];

  // The zoom at which the whole map shows, with the names of the clusters, which keep their size.
  let least = 1;
  const whole = () => least;
  function fit() {
    const [w, h] = [(width - room.left - room.right) / 2, (height - room.top - room.bottom) / 2];
    least = Math.min(w / half[0], h / half[1], 1.6);
    for (const { nameAt, lines, long } of clusters) {
      if (nameAt[1] < 0) least = Math.min(least, (h - lines.length * 20 - 12) / -nameAt[1]);
      if (nameAt[0] !== 0) least = Math.min(least, (w - long / 2 - 12) / Math.abs(nameAt[0]));
    }
    // A window can be too low for the names.
    least = Math.max(least, (0.7 * Math.min(w / half[0], h / half[1])));
  }
  const middle = () => [
    room.left + (width - room.left - room.right) / 2,
    room.top + (height - room.top - room.bottom) / 2,
  ];
  const screen = (x, y) => [middle()[0] + (x - eye.x) * eye.zoom, middle()[1] + (y - eye.y) * eye.zoom];
  const world = (x, y) => [(x - middle()[0]) / eye.zoom + eye.x, (y - middle()[1]) / eye.zoom + eye.y];
  /** How close the picture is: 1 shows everything. */
  const closeness = () => eye.zoom / whole();
  /** Stars grow slower than the distances between them. */
  const scale = () => Math.min(1.9, Math.pow(eye.zoom, 0.55) * 1.15, Math.max(0.2, eye.zoom * 2.9));
  const radius = (star) => star.size * scale() * (star === over ? 1.35 : 1);
  const spot = (star) => screen(star.x, star.y);

  function need() {
    isStale = true;
    if (!frame) frame = requestAnimationFrame(draw);
  }

  /** The smoothest way from one view to another, which first goes back a little when the way is long,
   * and its length in seconds. After Van Wijk and Nuij, "Smooth and efficient zooming and panning",
   * in the form of `interpolateZoom` of d3-interpolate. */
  function wayTo(from, to) {
    const RHO = Math.SQRT2;
    const [w0, w1] = [width / from.zoom, width / to.zoom];
    const [dx, dy] = [to.x - from.x, to.y - from.y];
    const far = Math.hypot(dx, dy);
    if (far < 1e-6) {
      const length = Math.log(w1 / w0) / RHO;
      return { length: Math.abs(length), at: (t) => ({ x: to.x, y: to.y, zoom: width / (w0 * Math.exp(RHO * t * length)) }) };
    }
    const turn = (w, sign) => {
      const b = (w1 * w1 - w0 * w0 + sign * 4 * far * far) / (4 * w * far);
      return Math.log(Math.sqrt(b * b + 1) - b);
    };
    const [r0, r1] = [turn(w0, 1), turn(w1, -1)];
    const length = (r1 - r0) / RHO;
    return {
      length: Math.abs(length),
      at(t) {
        const r = RHO * t * length + r0;
        const u = (w0 / (2 * far)) * (Math.cosh(r0) * Math.tanh(r) - Math.sinh(r0));
        return { x: from.x + u * dx, y: from.y + u * dy, zoom: (width * Math.cosh(r)) / (w0 * Math.cosh(r0)) };
      },
    };
  }

  /** Flies to a view. A turn of the wheel or a drag stops the flight where it is. */
  function fly(x, y, zoom) {
    Object.assign(goal, { x, y, zoom: Math.max(whole(), Math.min(4, zoom)) });
    flight = null;
    const isThere = Math.hypot(goal.x - eye.x, goal.y - eye.y) * eye.zoom < 1 && Math.abs(goal.zoom / eye.zoom - 1) < 0.002;
    if (isThere || still.matches || frames === 0) Object.assign(eye, goal);
    else if (width) {
      const way = wayTo({ ...eye }, { ...goal });
      flight = { way, start: 0, long: Math.max(500, Math.min(1000, way.length * 1000)) };
    }
    need();
  }

  function zoomBy(factor, x = middle()[0], y = middle()[1]) {
    if (flight) Object.assign(goal, eye);
    flight = null;
    const zoom = Math.max(whole(), Math.min(4, goal.zoom * factor));
    // The point under the mouse stays under it.
    const [dx, dy] = [x - middle()[0], y - middle()[1]];
    goal.x += dx / goal.zoom - dx / zoom;
    goal.y += dy / goal.zoom - dy / zoom;
    goal.zoom = zoom;
    if (zoom <= whole() * 1.01) [goal.x, goal.y] = [0, 0];
    need();
  }

  function reset() {
    opened = null;
    fly(0, 0, whole());
  }

  function openCluster(cluster) {
    opened = cluster.at;
    const [w, h] = [width - room.left - room.right, height - room.top - room.bottom];
    fly(cluster.x, cluster.y, Math.min((w * 0.42) / cluster.width, (h * 0.42) / cluster.height, 2.2));
  }

  // ---- The lights ----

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

  function use(made, values = {}) {
    gl.useProgram(made);
    const set = (name, ...value) => {
      const place = gl.getUniformLocation(made, name);
      if (place) gl["uniform" + value.length + "f"](place, ...value);
    };
    set("size", width, height);
    set("middle", ...middle());
    set("eye", eye.x, eye.y);
    set("zoom", eye.zoom);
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
    options.box.append(probe);
    colors = Array.from({ length: SHAPES }, (_, place) => {
      probe.className = "sign s" + place;
      const numbers = getComputedStyle(probe).backgroundColor.match(/[\d.]+/g) || [128, 128, 128];
      return numbers.slice(0, 3).map((number) => number / 255);
    });
    probe.remove();
    stars.forEach((star, at) => {
      const sign = options.signOf(star.item.kind);
      const color = star.isOwner ? [1, 0.93, 0.78] : colors[sign];
      const waits = star.item.status === "draft" || star.item.status === "set-aside";
      tints.set([...color, (star.isOwner ? 9 : sign) + (waits ? 16 : 0)], at * 4);
      glows.set([...(star.cluster === null ? color : hue(star.cluster)), 1], at * 4);
    });
    need();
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

  const neighbors = new Map(stars.map((star) => [star, new Set()]));
  for (const link of links) {
    neighbors.get(link.a).add(link.b);
    neighbors.get(link.b).add(link.a);
  }

  function drawRibbons(list, wide) {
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

  const isWaiting = (star) => star.item.status === "draft" || star.item.status === "set-aside";

  /** Whether a star stands in the part of the window that shows the map, or this far beside it. */
  function isInside(star, beside) {
    const [x, y] = spot(star);
    return x > room.left - beside && y > -beside && x < width + beside && y < height + beside;
  }

  /** The links that show: the main ones, and from close by all that end in the window. */
  function shownLinks() {
    const near = Math.max(0, Math.min(1, (closeness() - 1.4) / 1.2));
    const list = [];
    let extra = 0;
    for (const link of links) {
      if (link.isMain) list.push([link, 1]);
      else if (near > 0 && extra < LINKS && isInside(link.a, 60) && isInside(link.b, 60)) {
        extra += 1;
        list.push([link, near]);
      }
    }
    return list;
  }

  /** Whether nobody asks the map for anything, so that a soft light can run now and then. */
  const isResting = () => !still.matches && !isCalm && !over && !marked && !chosen && !history;

  /** Lets a light run along one link after the other, and says whether one runs. */
  function runSoft(time) {
    if (!isResting()) soft = [];
    else {
      soft = soft.filter((one) => time - one.start < SOFT);
      const newest = soft[soft.length - 1];
      if (!newest || time - newest.start >= NEXT) {
        const isFree = ([link, part]) => part > 0.3 && isInside(link.a, 0) && isInside(link.b, 0) && !soft.some((one) => one.link === link);
        const free = shownLinks().filter(isFree);
        if (free.length > 0) soft.push({ link: free[Math.floor(Math.random() * free.length)][0], start: time });
      }
    }
    return soft.length > 0;
  }

  function drawLights() {
    gl.viewport(0, 0, back.width, back.height);
    gl.disable(gl.BLEND);
    for (const at of [0, 1, 2]) gl.disableVertexAttribArray(at);
    use(sky);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);

    // Many stars in one place would add up to white.
    const crowd = Math.min(1, Math.max(0.35, eye.zoom));
    const strength = 0.12 * (stars.length > 400 ? 0.6 * crowd : 1);
    use(cloud, { wide: 105 * Math.max(0.28, eye.zoom), strength });
    feed(buffers.at, 0, 2, spots);
    feed(buffers.look, 1, 4, looks);
    feed(buffers.glow, 2, 4, glows);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, stars.length);

    const quiet = [0.56, 0.65, 0.85];
    const warm = [1, 0.86, 0.62];
    const dim = over ? 0.25 : 1;
    const list = [];
    const shown = shownLinks();
    const thin = Math.max(0.2, Math.min(1, 900 / shown.length));
    shown.forEach(([link, part]) => {
      const lights = Math.min(link.a.light, link.b.light);
      const grown = history ? Math.max(0, Math.min(1, (now - Math.max(link.a.born, link.b.born)) / 700)) : 1;
      if (lights < 0.02 || grown <= 0) return;
      list.push({
        link,
        color: link.ofOwner ? warm : quiet,
        alpha: (link.ofOwner ? 0.18 : (links.length > 600 ? 0.16 : 0.2) * thin) * part * lights * dim,
        grown,
        waits: isWaiting(link.a) || isWaiting(link.b),
      });
    });
    // Behind a page no links show, because the lines beside the page are its own.
    if (!isCalm) drawRibbons(list, 0.9);
    drawRibbons(
      soft.map(({ link, start }) => ({ link, color: link.ofOwner ? warm : quiet, run: (now - start) / SOFT, alpha: 0.45 * Math.sin((Math.PI * (now - start)) / SOFT) })),
      1.4,
    );
    if (over) {
      const around = links.filter((link) => (link.a === over || link.b === over) && link.a.light > 0.05 && link.b.light > 0.05);
      const color = (link) => tints.slice((link.a === over ? link.b : link.a).number * 4).slice(0, 3);
      // A light runs from the star under the mouse to each neighbor, again and again.
      const run = still.matches ? 0 : ((now - since) % RUN) / RUN;
      drawRibbons(
        around.slice(0, 200).map((link) => ({ link, color: color(link), alpha: 0.85, run: link.a === over || run === 0 ? run : 1 - run })),
        1.8,
      );
    }
    // Many stars close together would melt into one light.
    use(star_, { grow: scale(), glowing: Math.max(0.12, Math.min(1, eye.zoom * 3)) });
    feed(buffers.at, 0, 2);
    feed(buffers.look, 1, 4);
    feed(buffers.tint, 2, 4, tints);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, stars.length);
  }

  // ---- The names ----

  const SERIF = '"Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif';
  const SANS = 'system-ui, "Segoe UI", Roboto, sans-serif';

  function write(text, x, y, color) {
    ink.lineJoin = "round";
    ink.lineWidth = 4;
    ink.strokeStyle = "#070a14";
    ink.strokeText(text, x, y);
    ink.fillStyle = color;
    ink.fillText(text, x, y);
  }

  function cut(text, most) {
    return text.length > most ? text.slice(0, most).replace(/\s+\S*$/, "") + "…" : text;
  }

  /** A title on one line or two, each short enough to stand beside a star. */
  function lines(title) {
    if (title.length <= 26) return [title];
    const end = title.lastIndexOf(" ", 26);
    return end < 8 ? [cut(title, 26)] : [title.slice(0, end), cut(title.slice(end + 1), 26)];
  }

  /** The zoom from which the names of the items show. The first view has only those of the clusters. */
  const near = () => (clusters.length > 0 ? Math.max(1.1, whole() * 1.25) : 0);

  /** The name of a star as it stands now: its box, its lines and where they start. */
  function nameOf(star, side) {
    const [x, y] = spot(star);
    const size = star.isOwner ? 17 : 13.5;
    const isBold = star.isOwner || star === over;
    const font = `${isBold ? "600 " : ""}${size}px ${star.isOwner ? SERIF : SANS}`;
    const rows = lines(star === over ? star.name : star.short).map((text) => ({ text, font, high: size + 4, color: "#ecebe6" }));
    if (star.isNear && !star.isOwner && star.word && (star === over || star.word.length <= 24)) {
      rows.push({ text: cut(star.word, 40), font: `italic 13px ${SERIF}`, high: 16, color: "#d9be6a" });
    }
    let long = 0;
    for (const row of rows) {
      ink.font = row.font;
      long = Math.max(long, ink.measureText(row.text).width);
    }
    const high = rows.reduce((sum, row) => sum + row.high, 0);
    const far = radius(star) + 7;
    // Below the star first, then to its right, to its left and above it.
    const [dx, dy] = [[0, 1], [1, 0], [-1, 0], [0, -1]][side];
    const left = x + dx * far - (dx < 0 ? long : dx === 0 ? long / 2 : 0);
    const top = y + dy * far - (dy < 0 ? high : dy === 0 ? high / 2 : 0);
    return { rows, dx, left, top, long, box: [left - 3, top - 2, left + long + 3, top + high + 2] };
  }

  /** The box of the name of a cluster. It stands at one place of the map, whatever the mouse does. */
  function clusterBox(cluster) {
    const [x, y] = screen(...cluster.nameAt);
    return [x - cluster.long / 2 - 5, y - cluster.lines.length * 20, x + cluster.long / 2 + 5, y];
  }

  /** Measures the names of the clusters, and finds the zoom from which each covers no larger one. */
  function measure() {
    ink.font = `600 16px ${SERIF}`;
    ink.letterSpacing = "2.2px";
    clusters.forEach((cluster, at) => {
      cluster.long = Math.max(...cluster.lines.map((line) => ink.measureText(line).width));
      for (const other of clusters.slice(0, at)) {
        const [dx, dy] = [cluster.nameAt[0] - other.nameAt[0], cluster.nameAt[1] - other.nameAt[1]];
        const lower = dy > 0 ? cluster : other;
        const free = Math.min(((cluster.long + other.long) / 2 + 12) / Math.abs(dx), (lower.lines.length * 20) / Math.abs(dy));
        cluster.from = Math.max(cluster.from, free);
      }
    });
    ink.letterSpacing = "0px";
  }

  const covers = (a, b) => a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1];

  /** Decides which names show. A name covers no other name and no control, and the item with the most
   * links comes first. A name that shows keeps its side while that is free, so that it does not jump. */
  function placeNames() {
    const taken = options.controls();
    const isFree = (box) => box[0] > room.left + 4 && box[2] < width - 4 && box[3] < height - 4 && !taken.some((other) => covers(box, other));
    for (const cluster of clusters) {
      const box = clusterBox(cluster);
      cluster.named = !history && !isCalm && eye.zoom >= cluster.from && box[0] > room.left && !taken.some((other) => covers(box, other));
    }
    taken.push(...clusters.filter((cluster) => cluster.named).map(clusterBox));
    const wants = (star) =>
      star === over || star.isOwner || (star.cluster !== null && star.cluster === opened) || marked?.has(star.at) ||
      (over && neighbors.get(over).has(star)) ||
      // A name goes a little later than it comes, so that it does not flicker.
      eye.zoom >= near() * (star.named ? 0.9 : 1);
    const seen = isCalm ? [] : ranked.filter((star) => star.light > 0.2 && isInside(star, 0));
    const lights = seen.slice(0, 400).map((star) => {
      const [[x, y], r] = [spot(star), radius(star)];
      return { star, box: [x - r, y - r, x + r, y + r] };
    });
    const shown = new Map();
    const wanted = seen.filter((star) => star !== over && wants(star));
    if (over) wanted.unshift(over);
    for (const star of wanted) {
      if (shown.size >= NAMES) break;
      const sides = star.named && !star.isOwner ? [star.side, 0, 1, 2, 3] : [0, 1, 2, 3];
      const boxes = sides.map((side) => ({ side, box: nameOf(star, side).box })).filter((one) => isFree(one.box));
      const isClear = ({ box }) => !lights.some((light) => light.star !== star && covers(box, light.box));
      const best = boxes.find(isClear) || (star === over ? boxes[0] || { side: star.side, box: nameOf(star, star.side).box } : null);
      if (!best) continue;
      taken.push(best.box);
      shown.set(star, best.side);
    }
    for (const star of stars) {
      star.named = shown.has(star);
      if (star.named) star.side = shown.get(star);
    }
  }

  /** Writes the names, and says whether one still comes or goes. */
  function writeNames(step) {
    ink.setTransform(ratio, 0, 0, ratio, 0, 0);
    ink.clearRect(0, 0, width, height);
    let isFading = false;
    const fade = (one) => {
      const end = one.named ? 1 : 0;
      const by = still.matches ? 1 : step / FADE;
      one.ink = end > one.ink ? Math.min(end, one.ink + by) : Math.max(end, one.ink - by);
      if (one.ink !== end) isFading = true;
      return one.ink > 0;
    };
    ink.textAlign = "center";
    for (const cluster of clusters.filter(fade)) {
      const [x, , , low] = clusterBox(cluster);
      const isPointed = cluster === pointed;
      ink.font = `600 16px ${SERIF}`;
      ink.letterSpacing = "2.2px";
      const rows = cluster.lines.map((line, at) => [line, x + cluster.long / 2 + 5, low - 5 - (cluster.lines.length - 1 - at) * 20]);
      // A dark ground under the name, so that the links behind it do not cross the letters.
      const alpha = cluster.ink * (isPointed ? 1 : over ? 0.4 : 0.85) * (marked || chosen ? 0.5 : 1);
      ink.globalAlpha = alpha * 0.8;
      ink.lineJoin = "round";
      ink.lineWidth = 12;
      ink.strokeStyle = "#070a14";
      for (const row of rows) ink.strokeText(...row);
      ink.globalAlpha = alpha;
      for (const row of rows) write(...row, isPointed ? "#ecebe6" : "#a5a6a8");
    }
    ink.letterSpacing = "0px";
    for (const star of stars.filter(fade)) {
      const { rows, dx, left, top, long } = nameOf(star, star.side);
      ink.textAlign = dx > 0 ? "left" : dx < 0 ? "right" : "center";
      const x = dx > 0 ? left : dx < 0 ? left + long : left + long / 2;
      ink.globalAlpha = star.ink * Math.min(1, star.light);
      let y = top;
      for (const row of rows) {
        ink.font = row.font;
        write(row.text, x, y + row.high - 5, row.color);
        y += row.high;
      }
    }
    ink.globalAlpha = 1;
    return isFading;
  }

  // ---- The loop ----

  /** How bright each star has to be now. */
  function aim(star) {
    if (history && star.born === Infinity) return 0;
    if (chosen) return chosen.has(star.at) || star.isOwner ? 1 : 0.12;
    if (marked) return marked.has(star.at) ? 1 : 0.13;
    if (over) return star === over || neighbors.get(over).has(star) ? 1 : 0.28;
    return 1;
  }

  function draw(time) {
    frame = 0;
    if (!width) return;
    const step = Math.min(50, last ? time - last : 16);
    last = time;
    now = time;
    frames += 1;
    const isJump = still.matches;
    let isMoving = false;
    if (flight) {
      flight.start ||= time;
      const t = Math.min(1, (time - flight.start) / flight.long);
      // Slow at both ends.
      Object.assign(eye, t < 1 ? flight.way.at(t < 0.5 ? 4 * t ** 3 : 1 - 4 * (1 - t) ** 3) : goal);
      if (t < 1) isMoving = true;
      else flight = null;
    } else {
      for (const key of ["x", "y", "zoom"]) {
        const rest = goal[key] - eye[key];
        const isSmall = Math.abs(rest) < (key === "zoom" ? 0.0005 : 0.05 / eye.zoom);
        eye[key] = isJump || isSmall ? goal[key] : eye[key] + rest * (1 - Math.exp(-step / 80));
        if (eye[key] !== goal[key]) isMoving = true;
      }
    }
    if (history) isMoving = playOn(time) || isMoving;
    stars.forEach((star, at) => {
      const rest = aim(star) - star.light;
      star.light = isJump || Math.abs(rest) < 0.01 ? star.light + rest : star.light + rest * (1 - Math.exp(-step / 120));
      if (star.light !== aim(star)) isMoving = true;
      spots.set([star.x, star.y], at * 2);
      const age = history ? (now - star.born) / 900 : 2;
      const isBirth = age >= 0 && age < 1 && !isJump;
      if (isBirth) isMoving = true;
      const ring = isBirth ? [1 - age, 1 - age] : star.item.fresh && !history ? [1, 0.75] : [0, 0];
      const size = star.size * (star === over ? 1.35 : 1) * (isBirth ? 1 + (1 - age) * 0.8 : 1);
      looks.set([size, star.light, ...ring], at * 4);
    });
    if (over && !isJump) since ||= time;
    // A light alone moves no star and no name, so the names stay as they are written.
    const isRunning = runSoft(time) || (over !== null && !isJump);
    drawLights();
    // While things move, the names get their places only now and then, and fade between them.
    if ((isStale || isMoving) && (!isMoving || time - placed > FADE)) {
      placeNames();
      placed = time;
      [isStale, isWritten] = [false, false];
    }
    if (isMoving || !isWritten) isWritten = !writeNames(step) && !isMoving;
    if (isMoving) isStale = true;
    spent = spent * 0.95 + step * 0.05;
    // Nothing is drawn while nothing changes.
    if (isMoving || isRunning || !isWritten || isStale) frame ||= requestAnimationFrame(draw);
    else last = 0;
  }

  // ---- The history: each star lights up on the day on which its item was saved ----

  /** Starts at the first item, and calls `tell` with the day that shows and with null at the end. */
  function play(days, tell) {
    history = { days, tell, start: 0, day: -1 };
    for (const star of stars) if (!star.isOwner) [star.born, star.light] = [Infinity, 0];
    if (still.matches) finish();
    need();
  }

  function finish() {
    if (!history) return;
    for (const star of stars) star.born = -Infinity;
    const { tell } = history;
    history = null;
    tell(null);
    need();
  }

  /** Lights the stars of the days that have come, and says whether the history goes on. */
  function playOn(time) {
    history.start ||= time;
    const day = Math.floor(((time - history.start) / options.length) * history.days.length);
    while (history.day < Math.min(day, history.days.length - 1)) {
      history.day += 1;
      for (const at of history.days[history.day].items) starOf.get(at).born = time;
      history.tell(history.days[history.day]);
    }
    // The last stars get the time to light up.
    if (time - history.start > options.length + 900) finish();
    return history !== null;
  }

  // ---- The mouse ----

  function hit(event) {
    const box = front.getBoundingClientRect();
    const [x, y] = [event.clientX - box.left, event.clientY - box.top];
    let [best, least] = [null, 13];
    for (const star of stars) {
      if (star.light < 0.3) continue;
      const [sx, sy] = spot(star);
      const away = Math.hypot(sx - x, sy - y) - radius(star) * 0.6;
      if (away < least) [best, least] = [star, away];
    }
    if (best && least < 4) return { star: best };
    const isIn = (box) => x > box[0] && x < box[2] && y > box[1] && y < box[3];
    const star = stars.find((one) => one.named && isIn(nameOf(one, one.side).box));
    if (star) return { star };
    const named = clusters.find((one) => one.named && isIn(clusterBox(one)));
    if (named) return { cluster: named };
    if (best) return { star: best };
    // From far away a cloud is easier to hit than a star.
    const [wx, wy] = world(x, y);
    const cluster = clusters.find((one) => Math.hypot((wx - one.x) / one.width, (wy - one.y) / one.height) < 0.9);
    return cluster ? { cluster } : {};
  }

  function setOver(star) {
    if (star === over) return;
    over = star;
    // The light starts with the next frame, and the name shows at once.
    [since, placed] = [0, -Infinity];
    options.over(star ? star.at : null, star !== null && screen(star.x, star.y)[0] < middle()[0]);
    need();
  }

  function setPointed(cluster) {
    if (cluster === pointed) return;
    pointed = cluster;
    need();
  }

  let drag = null;
  front.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    drag = { x: event.clientX, y: event.clientY, far: 0 };
    front.setPointerCapture(event.pointerId);
  });
  front.addEventListener("pointermove", (event) => {
    if (!drag) {
      const found = hit(event);
      front.style.cursor = found.star || found.cluster ? "pointer" : "";
      setOver(found.star || null);
      setPointed(found.cluster || null);
      return;
    }
    const [dx, dy] = [event.clientX - drag.x, event.clientY - drag.y];
    drag.far += Math.abs(dx) + Math.abs(dy);
    [drag.x, drag.y] = [event.clientX, event.clientY];
    if (drag.far < 5) return;
    setOver(null);
    if (flight) Object.assign(goal, eye);
    flight = null;
    const clamp = (value, most) => Math.max(-most, Math.min(most, value));
    goal.x = clamp(goal.x - dx / eye.zoom, half[0]);
    goal.y = clamp(goal.y - dy / eye.zoom, half[1]);
    [eye.x, eye.y] = [goal.x, goal.y];
    need();
  });
  front.addEventListener("pointerup", (event) => {
    const isClick = drag && drag.far < 5;
    drag = null;
    if (!isClick) return;
    const found = hit(event);
    if (found.star) options.open(found.star.at);
    else options.openCluster(found.cluster ? found.cluster.at : null);
  });
  front.addEventListener("pointercancel", () => (drag = null));
  front.addEventListener("pointerleave", () => {
    setOver(null);
    setPointed(null);
  });
  front.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      const box = front.getBoundingClientRect();
      const turn = Math.max(-80, Math.min(80, event.deltaY * (event.deltaMode === 1 ? 30 : 1)));
      zoomBy(Math.exp(-turn * (event.ctrlKey ? 0.01 : 0.003)), event.clientX - box.left, event.clientY - box.top);
    },
    { passive: false },
  );

  function resize() {
    const isWhole = !width || goal.zoom <= whole() * 1.02;
    [width, height, ratio] = [options.box.clientWidth, options.box.clientHeight, Math.min(2, devicePixelRatio || 1)];
    for (const canvas of [back, front]) [canvas.width, canvas.height] = [width * ratio, height * ratio];
    if (!width) return;
    fit();
    if (opened !== null) openCluster(clusters[opened]);
    else if (isWhole || goal.zoom < whole()) reset();
    // A window that changes its size takes the picture along at once.
    flight = null;
    Object.assign(eye, goal);
    need();
  }
  new ResizeObserver(resize).observe(options.box);
  still.addEventListener("change", need);
  // A computer that wakes up can have lost the picture. The address says what to show again.
  back.addEventListener("webglcontextlost", () => location.reload());
  readColors();
  measure();
  resize();

  return {
    zoomBy,
    reset,
    play,
    finish,
    isPlaying: () => history !== null,
    isStill: () => still.matches,
    /** Lets the lights rest behind a page. */
    calm(value) {
      isCalm = value;
      if (value) setOver(null);
      need();
    },
    /** Keeps the stars of these items bright; null for all. */
    mark(items) {
      marked = items;
      need();
    },
    /** The stars of one period of the history; null for all. */
    choose(items) {
      chosen = items;
      need();
    },
    /** The room that other things take at the sides of the window. */
    leave(sides) {
      const isWhole = goal.zoom <= whole() * 1.02;
      Object.assign(room, sides);
      fit();
      if (width && opened === null && (isWhole || goal.zoom < whole())) reset();
      need();
    },
    point(at) {
      setOver(at === null ? null : starOf.get(at) || null);
    },
    toCluster(at) {
      openCluster(clusters[at]);
    },
    toItem(at) {
      const star = starOf.get(at);
      opened = null;
      if (star) fly(star.x, star.y, Math.max(goal.zoom, whole() * 1.6));
    },
    /** Where a star stands in the window, or null when it does not show. */
    boxOf(at) {
      const star = starOf.get(at);
      if (!star || !width) return null;
      const [[x, y], r] = [spot(star), radius(star)];
      return x < 0 || y < 0 || x > width || y > height ? null : new DOMRect(x - r, y - r, r * 2, r * 2);
    },
    clusters,
    /** What a test reads: where each name stands, how bright the stars are and how long a frame takes. */
    state: () => ({
      names: [
        ...clusters.filter((one) => one.named).map((one) => ({ name: one.name, box: clusterBox(one), spot: null })),
        ...stars.filter((one) => one.named).map((one) => ({ name: one.name, box: nameOf(one, one.side).box, spot: spot(one) })),
      ],
      stars: stars.map((one) => ({ name: one.name, cluster: one.cluster, spot: spot(one) })),
      whole: whole(),
      from: clusters.map((one) => [one.name, one.from]),
      lit: stars.filter((star) => star.light > 0.5).map((star) => star.at),
      eye: { ...eye },
      soft: soft.length,
      frames,
      frame: spent,
    }),
  };
}
