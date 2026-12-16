// SPDX-License-Identifier: GPL-3.0-only

import type { App, State } from "../app.ts";

/** A part of the window that can be put in and taken out. */
export interface View {
  readonly element: HTMLElement;
  /** Told about every change of the state while the view is shown. */
  update?(state: Readonly<State>, changed: ReadonlySet<keyof State>): void;
  /** Called once the element is in the page and has a size. */
  shown?(): void;
  /** Must end timers, listeners on the window and animations. */
  destroy?(): void;
}

export type MakeView = (app: App) => View;
