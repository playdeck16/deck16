// SPDX-License-Identifier: GPL-3.0-only

// Builds elements. Text always goes in as text: nothing in the interface
// turns a string into markup, so foreign text (server names, mod
// descriptions) can never become part of the page. A test keeps it so.

type Child = Node | string | null | undefined | false;
type Style = Record<string, string>;

export interface Attributes {
  class?: string;
  style?: Style;
  /** Short hint shown after a moment of hovering. */
  tip?: string;
  on?: { [K in keyof HTMLElementEventMap]?: (event: HTMLElementEventMap[K]) => void };
  [name: string]: unknown;
}

function apply(element: Element, attributes: Attributes): void {
  for (const [name, value] of Object.entries(attributes)) {
    if (value === undefined || value === null || value === false) continue;
    if (name === "class") element.setAttribute("class", String(value));
    else if (name === "tip") element.setAttribute("data-tip", String(value));
    else if (name === "style") css(element as HTMLElement, value as Style);
    else if (name === "on") {
      for (const [type, listener] of Object.entries(value as object)) {
        element.addEventListener(type, listener as EventListener);
      }
    } else element.setAttribute(name, value === true ? "" : String(value));
  }
}

/** Sets style values one by one; the content rules forbid style attributes. */
export function css(element: HTMLElement | SVGElement, style: Style): void {
  for (const [name, value] of Object.entries(style)) element.style.setProperty(name, value);
}

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attributes: Attributes = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  apply(element, attributes);
  for (const child of children) if (child) element.append(child);
  return element;
}

/** Takes a short text apart, so that a sentence that does not fit any more
 *  goes to the next line as a whole (`.sentence` in controls.css). */
export function sentences(text: string): Child[] {
  const all = text.split(/(?<=[.!?…])\s+(?=[^\p{Ll}])/u);
  if (all.length < 2) return [text];
  return all.flatMap((one, i) => [i > 0 && " ", h("span", { class: "sentence" }, one)]);
}

export function svg(
  tag: string,
  attributes: Record<string, string | number> = {},
  ...children: SVGElement[]
): SVGElement {
  const element = document.createElementNS("http://www.w3.org/2000/svg", tag);
  apply(element, attributes);
  element.append(...children);
  return element;
}

/**
 * Draws a picture that stays as it is, and draws it again when the graphics
 * card has forgotten it: after its driver has been started anew, as Windows
 * does when a game brings it down, every canvas comes back empty.
 */
export function drawKept(canvas: HTMLCanvasElement, draw: () => void): void {
  draw();
  canvas.addEventListener("contextrestored", draw);
}
