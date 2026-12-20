// SPDX-License-Identifier: GPL-3.0-only

// Turns the platform against its box when the games change. A platform that
// was rendered turning brings its own pictures, one per step, and the steps
// are blended into each other. The others are flat pictures, so the platform
// is put together again as the solid it shows: a top with straight or round
// edges and sloping sides. Every point of the turned solid is looked up in
// the picture. Unturned, that gives the picture itself.

import { padSource } from "../components/pictures.ts";
import type { App } from "../app.ts";
import type { Pad } from "../data/games.ts";
import { h } from "../design/dom.ts";

/** Room around the picture for corners that stick out on the way. */
const MARGIN = 0.12;

const VERTEX = `
attribute vec2 corner;
varying vec2 at;
void main() {
  at = vec2(corner.x, 1.0 - corner.y);
  gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}`;

// Lengths are shares of the picture's width; y goes down, z to the viewer.
const FRAGMENT = `
precision highp float;
varying vec2 at;
uniform sampler2D picture;
uniform float turned;   // radians
uniform float ratio;    // height by width of the picture
uniform float centre;   // of the top, as a share of the height
uniform float sides;    // 0 if it is round
uniform float repeat;   // the angle after which the sides look the same
uniform vec3 size;      // half width on top, half width below, height
const float FLAT = 0.2; // how flat circles look from this height
const float PI = 3.14159265;

float wrap(float angle, float period) {
  return angle - period * floor(angle / period + 0.5);
}
/* The distance from the axis, measured so that each edge has one value. */
float edge(vec2 p) {
  if (sides < 1.0) return length(p);
  return length(p) * cos(wrap(atan(p.x, p.y) + turned, 2.0 * PI / sides));
}
vec4 look(float angle, float radius, float down) {
  vec2 p = vec2(0.5 + radius * sin(angle), centre * ratio + down + FLAT * radius * cos(angle));
  p.y /= ratio;
  if (p.x < 0.0 || p.x > 1.0 || p.y < 0.0 || p.y > 1.0) return vec4(0.0);
  return texture2D(picture, p);
}
void main() {
  float x = (at.x * (1.0 + 2.0 * ${MARGIN}) - ${MARGIN}) - 0.5;
  float y = (at.y * (1.0 + 2.0 * ${MARGIN}) - ${MARGIN}) * ratio - centre * ratio;
  vec2 top = vec2(x, y / FLAT);
  float down = 0.0;
  float slope = (size.y - size.x) / size.z;
  float before = edge(top) - size.x;
  float outside = 0.0;
  if (before > 0.0) {
    // Down the side until the line of sight meets it.
    float step = size.z * 1.12 / 16.0;
    bool met = false;
    for (int i = 1; i <= 16; i++) {
      float d = float(i) * step;
      float now = edge(vec2(x, (y - d) / FLAT)) - size.x - slope * d;
      if (now <= 0.0) {
        down = d - step * now / (now - before);
        met = true;
        break;
      }
      before = now;
    }
    // Past the edge only the glow of the picture is left, and not for long:
    // further in the picture there are sides that do not belong here.
    if (!met) {
      outside = smoothstep(0.0, 0.015, before);
      if (y > 0.0) down = size.z;
    }
  }
  vec2 p = vec2(x, (y - down) / FLAT);
  float radius = length(p);
  float angle = atan(p.x, p.y) + turned;
  vec4 colour = look(angle, radius, down);
  float moved = smoothstep(0.03, 0.2, abs(turned));
  if (down > 0.0) {
    // The picture does not show the far sides. They look like the near ones.
    float near = wrap(angle, repeat);
    float far = step(1.0, abs(wrap(angle, 2.0 * PI) - near));
    colour = mix(colour, look(near, radius, down), far * moved);
  }
  gl_FragColor = colour * (1.0 - outside * moved);
}`;

// The rendered steps lie in rows in one picture. The angle picks two of them.
const STEPS = `
precision highp float;
varying vec2 at;
uniform sampler2D picture;
uniform float turned;   // radians
uniform float frames;   // how many steps
uniform float columns;  // and how they lie
uniform float rows;
uniform float start;    // the angle of the first step, in degrees
uniform float step;     // between two steps
uniform float repeat;   // after this the platform looks the same; 0 if never
vec4 frame(float i) {
  float column = mod(i, columns);
  float row = floor(i / columns);
  return texture2D(picture, vec2((column + at.x) / columns, (row + at.y) / rows));
}
void main() {
  float f = (-degrees(turned) - start) / step;
  float first;
  float next;
  if (repeat > 0.0) {
    f = mod(f, frames);
    first = floor(f);
    next = mod(first + 1.0, frames);
  } else {
    f = clamp(f, 0.0, frames - 1.0);
    first = floor(f);
    next = min(first + 1.0, frames - 1.0);
  }
  gl_FragColor = mix(frame(first), frame(next), f - first);
}`;

interface Program {
  set: (name: string, ...values: number[]) => void;
  use: () => void;
}

interface Stage {
  canvas: HTMLCanvasElement;
  gl: WebGLRenderingContext;
  solid: Program;
  steps: Program;
}

/** One canvas for all platforms; only one of them turns at a time. */
let stage: Stage | null | undefined;
const textures = new Map<string, WebGLTexture>();
let stop = () => {};
/** How long the last step takes to give way to the picture, in ms. */
const SETTLE = 260;
let fading = 0;
/** Counts the turns asked for, so that a late one does not start. */
let asks = 0;

function program(gl: WebGLRenderingContext, fragment: string, corners: WebGLBuffer): Program | null {
  const made = gl.createProgram();
  if (!made) return null;
  for (const [type, source] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, fragment],
  ] as const) {
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(made, shader);
  }
  gl.linkProgram(made);
  if (!gl.getProgramParameter(made, gl.LINK_STATUS)) return null;
  const corner = gl.getAttribLocation(made, "corner");
  return {
    use: () => {
      gl.useProgram(made);
      gl.bindBuffer(gl.ARRAY_BUFFER, corners);
      gl.enableVertexAttribArray(corner);
      gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
    },
    set: (name, ...values) => {
      const place = gl.getUniformLocation(made, name);
      if (values.length === 3) gl.uniform3fv(place, values);
      else gl.uniform1f(place, values[0]!);
    },
  };
}

function setStage(): Stage | null {
  const canvas = h("canvas", { class: "pad-turning" });
  const gl = canvas.getContext("webgl", { premultipliedAlpha: true });
  const corners = gl?.createBuffer();
  if (!gl || !corners) return null;
  gl.bindBuffer(gl.ARRAY_BUFFER, corners);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
  const solid = program(gl, FRAGMENT, corners);
  const steps = program(gl, STEPS, corners);
  return solid && steps ? { canvas, gl, solid, steps } : null;
}

function upload(gl: WebGLRenderingContext, picture: TexImageSource): WebGLTexture | null {
  const made = gl.createTexture();
  if (!made) return null;
  gl.bindTexture(gl.TEXTURE_2D, made);
  try {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, picture);
  } catch {
    gl.deleteTexture(made);
    return null;
  }
  for (const side of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) {
    gl.texParameteri(gl.TEXTURE_2D, side, gl.CLAMP_TO_EDGE);
  }
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  return made;
}

function texture(gl: WebGLRenderingContext, name: string): boolean {
  const known = textures.get(name);
  if (known) {
    gl.bindTexture(gl.TEXTURE_2D, known);
    return true;
  }
  const picture = padSource(name);
  const made = picture ? upload(gl, picture) : null;
  if (!made) return false;
  textures.set(name, made);
  return true;
}

/**
 * The rendered steps of every platform. They are unpacked away from the page
 * and put onto the graphics card one by one while nothing moves, so that a
 * turn never waits for them.
 */
const steps = new Map<string, WebGLTexture>();
const coming = new Map<string, Promise<void>>();

/** Lets the page breathe between two platforms. */
const pause = () =>
  new Promise<void>((done) =>
    "requestIdleCallback" in window ? requestIdleCallback(() => done(), { timeout: 400 }) : setTimeout(done, 60),
  );

/** Fetches the steps of a platform in the background, ready for its turn. */
export function holdTurn(app: App, pad: Pad): Promise<void> {
  const name = pad.turn?.atlas;
  if (!name || steps.has(name)) return Promise.resolve();
  const known = coming.get(name);
  if (known) return known;
  const loading = fetchSteps(app, name).finally(() => coming.delete(name));
  coming.set(name, loading);
  return loading;
}

/** Gets the steps of all platforms ready, the one shown first. */
export async function holdTurns(app: App, pads: readonly Pad[]): Promise<void> {
  for (const pad of pads) {
    await holdTurn(app, pad);
    await pause();
  }
}

async function fetchSteps(app: App, name: string): Promise<void> {
  const address = app.picture(name);
  if (!address) return;
  let picture: ImageBitmap;
  try {
    const answer = await fetch(address);
    // Unpacked off the page, with the alpha the card expects.
    picture = await createImageBitmap(await answer.blob(), {
      premultiplyAlpha: "premultiply",
      colorSpaceConversion: "none",
    });
  } catch {
    return;
  }
  await pause();
  stage ??= setStage();
  if (stage && !stage.gl.isContextLost() && !steps.has(name)) {
    const { gl } = stage;
    // The picture has its alpha applied already.
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
    const made = upload(gl, picture);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
    if (made) steps.set(name, made);
  }
  picture.close();
}

/** Gets the graphics card ready, so that the first turn does not stutter. */
export function preparePads(names: readonly (string | undefined)[]): void {
  stage ??= setStage();
  for (const name of names) if (stage && name) texture(stage.gl, name);
}

/** How far the box is turned right now, in radians. */
function turnOf(body: HTMLElement): number {
  const { m11, m13 } = new DOMMatrix(getComputedStyle(body).transform);
  return Math.atan2(-m13, m11);
}

/** Turns a platform against its box for as long as `body` is animated. */
export function turnPad(element: HTMLElement | null, pad: Pad, body: HTMLElement): void {
  stop();
  if (!element) return;
  const picture = element.querySelector<HTMLElement>("canvas.pad-picture");
  const { shape, turn } = pad;
  let drawn: Program | null = null;
  let bound: WebGLTexture | null = null;
  asks++;
  if (picture && pad.picture && (turn || shape)) {
    stage ??= setStage();
    const live = stage && !stage.gl.isContextLost() ? stage : null;
    if (live && turn) {
      const made = steps.get(turn.atlas);
      const later = made ? undefined : coming.get(turn.atlas);
      if (later) {
        // Unpacking took longer than the old box needed to turn away.
        const asked = ++asks;
        void later.then(() => {
          if (asked === asks && element.isConnected) turnPad(element, pad, body);
        });
      }
      if (made) {
        live.steps.use();
        live.gl.bindTexture(live.gl.TEXTURE_2D, made);
        bound = made;
        drawn = live.steps;
        drawn.set("frames", turn.frames);
        drawn.set("columns", turn.columns);
        drawn.set("rows", Math.ceil(turn.frames / turn.columns));
        drawn.set("start", turn.start);
        drawn.set("step", turn.step);
        drawn.set("repeat", turn.repeat ?? 0);
      }
    } else if (live && shape) {
      live.solid.use();
      if (texture(live.gl, pad.picture)) {
        bound = textures.get(pad.picture) ?? null;
        const [sides, top, below, height] = shape;
        drawn = live.solid;
        drawn.set("ratio", pad.ratio);
        drawn.set("centre", pad.centre);
        drawn.set("sides", sides);
        drawn.set("repeat", (2 * Math.PI) / (sides || 8));
        drawn.set("size", top, below, height);
      }
    }
  }
  if (drawn && stage) {
    const { canvas, gl } = stage;
    const room = 1 + 2 * MARGIN;
    const sharp = Math.min(devicePixelRatio, 2);
    const width = Math.round(picture!.offsetWidth * room * sharp);
    const height = Math.round(picture!.offsetHeight * room * sharp);
    // A new size makes the card set the canvas up anew; the same size does not.
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    gl.viewport(0, 0, width, height);
    clearTimeout(fading);
    canvas.classList.remove("settling");
    picture!.after(canvas);
    element.classList.add("turning");
  }
  const gl = stage?.gl;
  let frame = 0;
  const draw = () => {
    const turned = turnOf(body);
    if (drawn && gl) {
      // Something else may have been unpacked onto the card meanwhile.
      drawn.use();
      gl.bindTexture(gl.TEXTURE_2D, bound);
      drawn.set("turned", turned);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
    const moving = body.getAnimations().some(({ playState }) => playState === "running");
    if (moving && element.isConnected) frame = requestAnimationFrame(draw);
    else if (Math.abs(turned) < 0.01 || !element.isConnected) settle();
  };
  stop = () => {
    stop = () => {};
    cancelAnimationFrame(frame);
    element.classList.remove("turning");
    clearTimeout(fading);
    if (drawn) stage?.canvas.classList.remove("settling");
    if (drawn) stage?.canvas.remove();
  };
  // At rest the picture comes back under the last step, which fades away, so
  // the hand-over from the steps to the sharper picture is not seen.
  const settle = () => {
    const canvas = drawn && element.isConnected ? stage?.canvas : undefined;
    if (!canvas) return stop();
    stop = () => {};
    cancelAnimationFrame(frame);
    element.classList.remove("turning");
    canvas.classList.add("settling");
    fading = window.setTimeout(() => {
      canvas.classList.remove("settling");
      canvas.remove();
    }, SETTLE);
  };
  draw();
}
