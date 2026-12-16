// SPDX-License-Identifier: GPL-3.0-only

// Every question the interface can ask, one function each.

import { call } from "./bridge.ts";
import type { ErrorInfo, Settings, Start } from "./types.ts";

export const start = () => call<Start>("start");

export const setSetting = (key: string, value: string | null) =>
  call<Settings>("set_setting", { key, value });

export const diagnosticsReport = () => call<unknown>("diagnostics_report");

export const thirdPartyLicenses = () => call<string>("third_party_licenses");

/** Opens a page from the app's fixed list in the user's browser. */
export const openLink = (name: string) => call<void>("open_link", { name });

export const reportProblem = (message: string) => call<void>("report_problem", { message });

/** Whatever was thrown, as an error with a code. */
export function asErrorInfo(thrown: unknown): ErrorInfo {
  if (typeof thrown === "object" && thrown !== null && "code" in thrown && "message" in thrown) {
    return thrown as ErrorInfo;
  }
  return { code: "", message: String(thrown) };
}
