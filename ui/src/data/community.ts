// SPDX-License-Identifier: GPL-3.0-only

// Where the people of a game meet today, for the foot of its server list.
// Only places that were open and busy when they were looked up, 2026-12-20;
// a game with none of its own has none here.

export interface Meeting {
  /** A name from crates/app/links.json. */
  link: string;
  name: string;
}

const OLDUNREAL: Meeting = { link: "discord-oldunreal", name: "OldUnreal" };

export const MEETINGS: Readonly<Record<string, readonly Meeting[]>> = {
  unreal: [OLDUNREAL, { link: "discord-unrealsp", name: "UnrealSP.org" }],
  ut99: [
    { link: "discord-ut99", name: "UT99.org" },
    OLDUNREAL,
    { link: "discord-bunnytrack", name: "BunnyTrack.net" },
  ],
  ut2004: [
    OLDUNREAL,
    { link: "discord-miasma", name: "MiASMA" },
    { link: "discord-omnipotents", name: "Omnip)o(tentS" },
  ],
  ut4: [
    { link: "discord-unrealpugs", name: "UnrealPUGs (EU)" },
    { link: "discord-utpugs", name: "UTPugs (NA)" },
    { link: "discord-instagib", name: "Instagib Nation" },
    { link: "discord-phoenix", name: "Phoenix Germany" },
    { link: "discord-carnage", name: "Unreal Carnage" },
    { link: "ut4stats", name: "UT4Stats" },
  ],
};
