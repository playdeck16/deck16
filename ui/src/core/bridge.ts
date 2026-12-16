// SPDX-License-Identifier: GPL-3.0-only

// The only file that knows the app runs in Tauri.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(command, args);
}

/** The address under which a picture can be loaded. */
export function artAddress(name: string): string {
  return convertFileSrc("", "deck16-art") + name;
}
