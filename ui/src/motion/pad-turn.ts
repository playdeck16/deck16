// SPDX-License-Identifier: GPL-3.0-only

// Turns the platform against its box when the games change. The pictures are
// flat, so the platform is put together again as the solid it shows: a top
// with straight or round edges and sloping sides. Every point of the turned
// solid is looked up in the picture. Unturned, that gives the picture itself.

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

interface Stage {
  canvas: HTMLCanvasElement;
  gl: WebGLRenderingContext;
  set: (name: string, ...values: number[]) => void;
}

/** One canvas for all platforms; only one of them turns at a time. */
let stage: Stage | null | undefined;
const pictures = new Map<string, HTMLImageElement>();
const textures = new Map<string, WebGLTexture>();
let stop = () => {};

function setStage(): Stage | null {
  const canvas = h("canvas", { class: "pad-turning" });
  const gl = canvas.getContext("webgl", { premultipliedAlpha: true });
  const program = gl?.createProgram();
  if (!gl || !program) return null;
  for (const [type, source] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, FRAGMENT],
  ] as const) {
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(gl.getAttribLocation(program, "corner"), 2, gl.FLOAT, false, 0, 0);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
  return {
    canvas,
    gl,
    set: (name, ...values) => {
      const place = gl.getUniformLocation(program, name);
      if (values.length === 3) gl.uniform3fv(place, values);
      else gl.uniform1f(place, values[0]!);
    },
  };
}

function texture(gl: WebGLRenderingContext, name: string): boolean {
  const known = textures.get(name);
  if (known) {
    gl.bindTexture(gl.TEXTURE_2D, known);
    return true;
  }
  const picture = pictures.get(name);
  const made = picture?.complete && picture.naturalWidth > 0 ? gl.createTexture() : null;
  if (!made) return false;
  gl.bindTexture(gl.TEXTURE_2D, made);
  try {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, picture!);
  } catch {
    return false;
  }
  for (const side of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) {
    gl.texParameteri(gl.TEXTURE_2D, side, gl.CLAMP_TO_EDGE);
  }
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  textures.set(name, made);
  return true;
}

/** Loads the pictures, so that the first turn does not have to wait. */
export function preparePads(app: App): void {
  for (const { look } of app.games) {
    const { picture } = look.pad;
    const address = app.picture(picture);
    if (!picture || !address || pictures.has(picture)) continue;
    const image = new Image();
    image.crossOrigin = "anonymous";
    image.src = address;
    pictures.set(picture, image);
  }
}

/** How far the box is turned right now, in radians. */
function turnOf(body: HTMLElement): number {
  const { m11, m13 } = new DOMMatrix(getComputedStyle(body).transform);
  return Math.atan2(-m13, m11);
}

/** Moves the rings of light along. They turn by themselves; this is extra. */
function pushLight(element: HTMLElement, radians: number): void {
  for (const ring of element.querySelectorAll(".sweep, .dashes")) {
    for (const animation of ring.getAnimations()) {
      const { duration, direction } = animation.effect!.getComputedTiming();
      const way = direction === "reverse" ? -1 : 1;
      const time = (radians / (2 * Math.PI)) * Number(duration) * way;
      animation.currentTime = Number(animation.currentTime) + Number(duration) + time;
    }
  }
}

/** Turns a platform against its box for as long as `body` is animated. */
export function turnPad(element: HTMLElement | null, pad: Pad, body: HTMLElement): void {
  stop();
  if (!element) return;
  const picture = element.querySelector<HTMLElement>("img.pad-picture");
  const { shape } = pad;
  let drawn: Stage | null = null;
  if (picture && shape && pad.picture) {
    stage ??= setStage();
    if (stage && !stage.gl.isContextLost() && texture(stage.gl, pad.picture)) drawn = stage;
  }
  if (drawn && shape) {
    const { canvas, gl, set } = drawn;
    const [sides, top, below, height] = shape;
    const room = 1 + 2 * MARGIN;
    const sharp = Math.min(devicePixelRatio, 2);
    canvas.width = Math.round(picture!.offsetWidth * room * sharp);
    canvas.height = Math.round(picture!.offsetHeight * room * sharp);
    gl.viewport(0, 0, canvas.width, canvas.height);
    set("ratio", pad.ratio);
    set("centre", pad.centre);
    set("sides", sides);
    set("repeat", (2 * Math.PI) / (sides || 8));
    set("size", top, below, height);
    picture!.after(canvas);
    element.classList.add("turning");
  }
  let last = turnOf(body);
  let frame = 0;
  const draw = () => {
    const turned = turnOf(body);
    pushLight(element, turned - last);
    last = turned;
    if (drawn) {
      drawn.set("turned", turned);
      drawn.gl.drawArrays(drawn.gl.TRIANGLE_STRIP, 0, 4);
    }
    const moving = body.getAnimations().some(({ playState }) => playState === "running");
    if (moving && element.isConnected) frame = requestAnimationFrame(draw);
    else if (Math.abs(turned) < 0.01 || !element.isConnected) stop();
  };
  stop = () => {
    stop = () => {};
    cancelAnimationFrame(frame);
    element.classList.remove("turning");
    drawn?.canvas.remove();
  };
  draw();
}
