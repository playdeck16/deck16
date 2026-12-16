// SPDX-License-Identifier: GPL-3.0-only

// The only file that knows the app runs in Tauri.

import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";

export function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(command, args);
}

/** Like `call`, for long work that reports on the way. */
export function callAndFollow<T, P>(
  command: string,
  args: Record<string, unknown>,
  onProgress: (progress: P) => void,
  name = "progress",
): Promise<T> {
  const progress = new Channel<P>();
  progress.onmessage = onProgress;
  return invoke<T>(command, { ...args, [name]: progress });
}

/** The address under which a picture can be loaded. */
export function artAddress(name: string): string {
  return convertFileSrc("", "deck16-art") + name;
}
