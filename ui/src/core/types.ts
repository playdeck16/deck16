// SPDX-License-Identifier: GPL-3.0-only

// The shapes the core sends, as far as the interface uses them. The core
// defines them (crates/core/src/api.rs, catalog/overview.rs, settings.rs).

export type Os = "macos" | "windows" | "linux" | "unknown";

export interface ErrorInfo {
  code: string;
  message: string;
  details?: string[];
}

export interface BuildInfo {
  app_id: string;
  app_version: string;
  os: Os;
  arch: string;
  profile: string;
  accepts_test_key: boolean;
}

export interface CatalogStatus {
  source: "bundled" | "stored";
  sequence: number;
  published: string;
  older_than_accepted: boolean;
  notes: { code: string; cause?: string; message: string }[];
}

export interface GameBuild {
  version: string;
  version_name: string;
  released: string;
  size: number;
  emulated: boolean;
  tested: boolean;
  min_os_version?: string;
}

export interface GameOverview {
  id: string;
  name: string;
  edition?: string;
  maintainer: string;
  stability: "stable" | "testing" | "unknown";
  available: boolean;
  reason?: string;
  build?: GameBuild;
  systems: { os: Os; offered: boolean }[];
}

export interface Settings {
  version: number;
  language: string | null;
  interface: Record<string, unknown>;
}

export interface Start {
  build: BuildInfo;
  catalog: CatalogStatus;
  machine: { os: Os; arch: string; games: GameOverview[] };
  settings: Settings;
  settings_problem?: ErrorInfo;
  art: string[];
}
