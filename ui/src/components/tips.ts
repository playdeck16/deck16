// SPDX-License-Identifier: GPL-3.0-only

// Small, quiet hints: shown after a moment over anything with a `tip`, and
// over buttons that have a name but no visible text.

import { h } from "../design/dom.ts";

const DELAY = 520;

function hintOf(element: Element): string {
  return (
    element.getAttribute("data-tip") ??
    (element.textContent?.trim() ? "" : (element.getAttribute("aria-label") ?? ""))
  );
}

export function installTips(): void {
  const bubble = h("div", { class: "tip", role: "tooltip" });
  document.body.append(bubble);
  let target: Element | null = null;
  let timer = 0;

  const hide = () => {
    clearTimeout(timer);
    target = null;
    bubble.classList.remove("on");
  };
  const show = (element: Element, text: string) => {
    if (target !== element || !element.isConnected) return;
    // Dialogs lie above everything else in the page, so the hint moves in.
    (element.closest("dialog") ?? document.body).append(bubble);
    bubble.textContent = text;
    const at = element.getBoundingClientRect();
    const { offsetWidth: width, offsetHeight: height } = bubble;
    const left = Math.max(8, Math.min(innerWidth - width - 8, at.left + at.width / 2 - width / 2));
    const above = at.top - height - 8;
    bubble.style.left = `${left}px`;
    bubble.style.top = `${above < 8 ? at.bottom + 8 : above}px`;
    bubble.classList.add("on");
  };

  document.addEventListener("pointerover", (event) => {
    if (event.pointerType === "touch") return;
    const element = (event.target as Element).closest("button,[data-tip]");
    if (element === target) return;
    hide();
    const text = element && hintOf(element);
    if (!text) return;
    target = element;
    timer = window.setTimeout(() => show(element, text), DELAY);
  });
  document.addEventListener("pointerout", (event) => {
    if (target && !target.contains(event.relatedTarget as Node | null)) hide();
  });
  for (const type of ["pointerdown", "wheel", "keydown"]) {
    document.addEventListener(type, hide, { passive: true });
  }
}
