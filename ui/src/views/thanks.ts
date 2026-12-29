// SPDX-License-Identifier: GPL-3.0-only

// The people and projects behind all this, with links to their own pages.

import type { App } from "../app.ts";
import { button } from "../components/controls.ts";
import { openDialog } from "../components/dialog.ts";
import { h } from "../design/dom.ts";

/** `link` is a name from crates/app/links.json. `gives`: they take donations. */
const PROJECTS = [
  { link: "oldunreal", mark: "OU", name: "OldUnreal", gives: true },
  { link: "333networks", mark: "33", name: "333networks", gives: true },
  { link: "internet-archive", mark: "IA", name: "Internet Archive", gives: true },
  { link: "wine", mark: "WI", name: "Wine", gives: true },
  { link: "codeweavers", mark: "CW", name: "CodeWeavers · CrossOver", gives: true },
  { link: "gcenx", mark: "GX", name: "Gcenx · Wine for Mac", gives: true },
  { link: "kron4ek", mark: "K4", name: "Kron4ek · Wine Builds", gives: false },
  { link: "sikarugir", mark: "SK", name: "Sikarugir", gives: true },
  { link: "mach9", mark: "M9", name: "Mach9 · mtld3d", gives: false },
  { link: "dxmt", mark: "DX", name: "DXMT · 3Shain", gives: false },
  { link: "dxvk", mark: "DV", name: "DXVK", gives: false },
  { link: "xemu", mark: "XE", name: "xemu", gives: true },
  { link: "pcsx2", mark: "P2", name: "PCSX2", gives: false },
  { link: "flycast", mark: "FC", name: "Flycast", gives: false },
  { link: "rpcs3", mark: "P3", name: "RPCS3", gives: true },
  { link: "xenia", mark: "XN", name: "Xenia · Xenia Canary", gives: false },
  { link: "xenios", mark: "XO", name: "XeniOS", gives: false },
  { link: "uc1-port", mark: "C1", name: "UnrealChampionshipPC · Grabisoft", gives: false },
  { link: "uc2-recomp", mark: "C2", name: "uc2-recomp · ClydeyEXE", gives: false },
  { link: "xboxrecomp", mark: "XR", name: "xboxrecomp · sp00nznet", gives: false },
  { link: "ut4ever", mark: "U4", name: "UT4ever · UT4 Master Server", gives: false },
  { link: "ut3sk", mark: "U3", name: "UT3.sk", gives: false },
  { link: "unreal-archive", mark: "UA", name: "Unreal Archive", gives: false },
  { link: "utcc", mark: "CC", name: "UT Custom Content", gives: false },
  { link: "netcodeplus", mark: "N+", name: "NetcodePlus · UT4 Community Launcher", gives: false },
  { link: "ulticross", mark: "UX", name: "UltiCross", gives: false },
  { link: "discord-utpugs", mark: "UP", name: "UTPugs", gives: false },
  { link: "discord-instagib", mark: "IN", name: "Instagib Nation", gives: false },
  { link: "unreal-hd-textures", mark: "HD", name: "Unreal HD Textures", gives: false },
  { link: "launchbox", mark: "LB", name: "LaunchBox Games Database", gives: false },
  { link: "epic", mark: "EP", name: "Epic Games", gives: false },
] as const;

/** What only some systems need: Windows plays its games by itself. */
const FOR_WINE: readonly string[] = ["wine", "codeweavers"];
const FOR_THE_MAC: readonly string[] = ["gcenx", "sikarugir", "mach9", "dxmt", "xenios"];
const FOR_LINUX: readonly string[] = ["kron4ek", "dxvk"];
const LEFT_OUT: Readonly<Record<string, readonly string[]>> = {
  macos: FOR_LINUX,
  windows: [...FOR_WINE, ...FOR_THE_MAC, ...FOR_LINUX],
  linux: FOR_THE_MAC,
};

export function openThanks(app: App): void {
  const projects = PROJECTS.filter(({ link }) => !LEFT_OUT[app.start.build.os]?.includes(link));
  openDialog(
    app,
    app.text("thanks.title"),
    h("p", { class: "lead" }, app.text("thanks.lead")),
    h(
      "ul",
      { class: "projects" },
      ...projects.map(({ link, mark, name, gives }) =>
        h(
          "li",
          {},
          h("div", { class: "mark", "aria-hidden": "true" }, mark),
          h("div", {}, h("b", {}, name), h("span", {}, app.text(`thanks.${link}`))),
          button({
            label: app.text(gives ? "thanks.love" : "thanks.thank"),
            kind: gives ? "primary" : "secondary",
            small: true,
            ...(gives && { icon: "heart" as const }),
            onClick: () => void app.openLink(link),
          }),
        ),
      ),
    ),
    h("p", { class: "note" }, app.text("thanks.foot")),
  );
}
