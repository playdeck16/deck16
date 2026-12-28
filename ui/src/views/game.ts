// SPDX-License-Identifier: GPL-3.0-only

// One game: its box to play with, and what there is to know and do.

import { type App, isComplete } from "../app.ts";
import { archiveHint } from "../components/archive-hint.ts";
import { createBox } from "../components/box.ts";
import { hdSwitch } from "../components/hd.ts";
import { askKey } from "../components/key.ts";
import { askToLeave } from "../components/leave.ts";
import { returnToGame } from "../core/commands.ts";
import { DEMO_GAMES, demoRows } from "../components/demos.ts";
import { askWhere, choiceOf } from "../components/missions.ts";
import { askToRemove } from "../components/uninstall.ts";
import { button, segment } from "../components/controls.ts";
import {
  consoleLevelText, consoleSwitch, LEVEL_GAMES, levelChoices, levelOf, levelSwitch, levelTuning, openRemastered, type Preset, tuningLines,
} from "../components/remastered.ts";
import { createPad, light } from "../components/pad.ts";
import { extraRating, ratingLine, ratingOf, ratingSign, ratingText } from "../components/rating.ts";
import { statusText } from "../components/status.ts";
import { storedServers } from "../core/commands.ts";
import { named } from "../core/systems.ts";
import type { ConsoleTitle, Rated, SystemFile } from "../core/types.ts";
import { atWork } from "../core/queue.ts";
import { h } from "../design/dom.ts";
import { COMING, type Coming, type Level } from "../data/coming.ts";
import { EXTRAS, type Game, type Look } from "../data/games.ts";
import { systemOf } from "../data/titles.ts";
import type { TextKey } from "../i18n/index.ts";
import { icon, systemMark } from "../design/icons.ts";
import { BoxMotion } from "../motion/box-motion.ts";
import { holdSteps } from "../motion/pad-steps.ts";
import { preparePads, turnPad } from "../motion/pad-turn.ts";
import { getBored } from "../motion/idle.ts";
import { clamp } from "../motion/physics.ts";
import { reducedMotion } from "../motion/reduced.ts";
import { installProgress, openInstallDialog, packageFacts, waitingNote } from "./install.ts";
import type { View } from "./view.ts";

const SYSTEMS = { macos: "macOS", windows: "Windows", linux: "Linux" } as const;

const LEVELS: Record<Level, TextKey> = {
  good: "coming.good",
  partly: "coming.partly",
  open: "coming.open",
  none: "coming.none",
};

const FILES: Record<SystemFile, TextKey> = {
  "xbox-boot-rom": "console.bootRom",
  "xbox-bios": "console.xboxBios",
  "playstation2-bios": "console.ps2Bios",
  "dreamcast-bios": "console.dcBios",
};

/** What the user still has to bring for a console title. */
function needs(app: App, title: ConsoleTitle): HTMLElement {
  const line = (text: string, there: boolean) =>
    h("li", { class: there ? "there" : "" }, h("i", { "aria-hidden": "true" }, there && icon("ok", 12)), text,
      h("small", {}, app.text(there ? "console.there" : "console.missing")));
  return h(
    "ul",
    { class: "needs" },
    line(title.game ?? app.text("console.game"), title.game !== undefined),
    ...title.files.map(([file, there]) => line(app.text(FILES[file]), there)),
  );
}

/** How a console title runs on each system today. */
function waysHere(app: App, coming: Coming): HTMLElement {
  return h(
    "ul",
    { class: "ways-here" },
    ...named(Object.keys(SYSTEMS) as (keyof typeof SYSTEMS)[], app.start.build.os).map((os) => {
      const way = coming.ways[os];
      const rated = os === app.start.build.os ? ratingOf(app, app.game) : undefined;
      return h(
        "li",
        { class: way.level },
        h("b", {}, systemMark(os, 15), SYSTEMS[os]),
        h("span", {}, rated ? app.text(`rating.${rated.rating}`) : app.text(LEVELS[way.level])),
        h("small", {}, app.text(way.how, { name: way.with ?? "" })),
      );
    }),
  );
}

/** One way to play the game, below its box. */
interface Card {
  version: Game;
  /** Where it is here as a port and in the emulator: which of them. */
  port?: boolean;
  name: string;
  rated: Rated | undefined;
  chosen: boolean;
}

export function gameView(app: App): View {
  const scene = h("div", { class: "scene" });
  const ways = h("div", { class: "ways" });
  const info = h("div", { class: "info" });
  const element = h(
    "section",
    { class: "game", "aria-label": app.text("nav.play") },
    h("div", { class: "stage" }, scene, ways),
    info,
  );
  const online = h("p", { class: "online", hidden: true });
  const progress = installProgress(app);
  let motion: BoxMotion | null = null;
  let body: HTMLElement | null = null;
  /** The timer of the box that turns away, 0 if none does. */
  let turn = 0;
  let shownPad = app.game.look.pad;

  /** Its upper edge is about level with the system and the year beside it,
   *  also in a full screen. The pad goes with it. */
  const boxHeight = () => {
    const most = clamp(innerWidth * 0.3, 240, 620);
    // A low window leaves the box less, so that the versions below it fit.
    const short = Math.max(0, 720 - innerHeight) * 0.6;
    return Math.round(clamp(innerHeight * 0.46 - short, 200, most));
  };
  /** The buttons of the versions, and which they are. */
  let shownWays = "";
  const wayButtons: HTMLElement[] = [];

  /** The versions of the game below its box: the one that runs best on the
   *  left, then the others, down to what hardly runs. Each one opens. */
  const putWays = () => {
    const versions = app.byRating(app.title);
    const os = app.start.build.os;
    // A game that is here in two ways, as a port and in the emulator, has a
    // card for each: then it is plain which of them starts.
    const cards = versions.flatMap((version): Card[] => {
      const console = app.state.consoles[version.id];
      const system = systemOf(version);
      if (!console?.also) {
        return [{ version, name: system, rated: ratingOf(app, version), chosen: version === app.game }];
      }
      const rated = app.start.ratings.filter(({ title }) => title === version.id);
      return [true, false].map((port) => ({
        version, port,
        name: app.text(port ? "ways.port" : "ways.emulated", { system }),
        rated: rated.find((one) => (one.port ?? false) === port),
        chosen: version === app.game && app.playsPort(version.id) === port,
      }));
    });
    const [best, ...others] = cards;
    if (!best) return;
    const how = ({ version, port, rated }: Card): string => {
      if (rated) return ratingText(app, rated);
      // What is known of the system is of the port.
      if (port === false) return app.text("coming.open");
      const way = os === "unknown" ? undefined : COMING[version.id]?.ways[os];
      return way ? app.text(LEVELS[way.level]) : "";
    };
    const first = best.rated?.recommended
      ? [icon("star", 12), app.text("rating.recommended")]
      : others.length > 0 ? [app.text("ways.best")] : [];
    // The buttons stay as they are and only change what they say: one that is
    // made anew between the press and the release of the mouse is never clicked.
    const state = (card: Card) => app.text(app.has(card.version.id) ? "systems.there" : "systems.missing");
    const known = cards.map(({ version, port }) => `${version.id}:${port}`).join(" ");
    if (known === shownWays) {
      cards.forEach((card, i) => {
        const element = wayButtons[i]!;
        element.setAttribute("aria-pressed", String(card.chosen));
        element.classList.toggle("there", app.has(card.version.id));
        const small = element.querySelector("small")!;
        if (small.textContent !== state(card)) small.textContent = state(card);
      });
      return;
    }
    shownWays = known;
    wayButtons.length = 0;
    ways.style.setProperty("--ways", String(cards.length));
    ways.replaceChildren(
      h("p", {}, ...first),
      ...(others.length > 0 ? [h("p", { class: "others" }, app.text("ways.also"))] : []),
      ...cards.map((card) => {
        const { version, port, name, rated, chosen } = card;
        const element = h(
          "button",
          {
            type: "button",
            class: `way${app.has(version.id) ? " there" : ""}`,
            "aria-pressed": String(chosen),
            tip: app.text("ways.tip", { system: name }),
            on: {
              click: () => {
                app.choose(version.id, "play");
                if (port !== undefined) void app.chooseConsoleWay(version.id, port);
              },
            },
          },
          h("b", {}, rated && ratingSign(rated), name),
          h("span", {}, how(card)),
          h("small", {}, state(card)),
        );
        wayButtons.push(element);
        return element;
      }),
    );
  };

  let lightTimer = 0;
  let stopLight = () => {};

  /** `lightAfter`: when the box turns in, its light waits for it. */
  const putBox = (lightAfter = 0) => {
    motion?.destroy();
    clearTimeout(lightTimer);
    stopLight();
    const { game } = app;
    const edition = app.edition(game);
    const height = boxHeight();
    const width = Math.round(height * edition.width);
    const box = createBox(app, game, height);
    body = h("div", { class: "body" }, box);
    const grip = h("div", { class: "float" }, body);
    shownPad = game.look.pad;
    // By the box as it is drawn: the small case of a Dreamcast game does not
    // fill the height, so its pad would be far too wide.
    const drawn = width * (edition.scale ?? 1);
    const pad = createPad(app, game.look.pad, Math.round(drawn * 0.8));
    pad.prepend(h("div", { class: "shadow" }));
    const before = ways.getBoundingClientRect().top;
    scene.replaceChildren(grip, pad);
    // Boxes differ a little in width, and their platforms in height with it.
    const way = before - ways.getBoundingClientRect().top;
    if (motion && Math.abs(way) > 0.5 && !reducedMotion()) {
      ways.animate([{ transform: `translateY(${way}px)` }, { transform: "none" }], { duration: 280, easing: "ease-out" });
    }
    lightTimer = window.setTimeout(() => {
      stopLight = light(pad);
    }, lightAfter);
    motion = new BoxMotion(
      { box, grip, body, pad: pad.querySelector(".pad-picture"), scene },
      { x: -6, y: 16 },
    );
  };

  /** The old box turns away, the new one turns in and settles. */
  const swapBox = () => {
    if (!body || reducedMotion()) {
      putBox();
      return;
    }
    // Already turning away: whatever is chosen by then turns in.
    if (turn) return;
    // From wherever they are, also in the middle of turning in.
    const from = getComputedStyle(body).transform;
    const oldPad = scene.querySelector<HTMLElement>(".pad");
    const lit = oldPad ? getComputedStyle(oldPad).opacity : "1";
    body.animate([{ transform: from }, { transform: "rotateY(90deg)" }], {
      duration: 230,
      easing: "cubic-bezier(.5,0,.9,.6)",
      fill: "forwards",
    });
    oldPad?.animate([{ opacity: lit }, { opacity: 0.25 }], { duration: 230, fill: "forwards" });
    turnPad(oldPad, shownPad, body);
    turn = window.setTimeout(() => {
      turn = 0;
      if (!element.isConnected) return;
      putBox(520);
      body!.animate(
        [
          { transform: "rotateY(-90deg)", easing: "cubic-bezier(.25,.7,.35,1)" },
          { transform: "rotateY(3.5deg)", offset: 0.62, easing: "ease-in-out" },
          { transform: "rotateY(-1deg)", offset: 0.84, easing: "ease-in-out" },
          { transform: "rotateY(0)" },
        ],
        { duration: 820 },
      );
      scene
        .querySelector(".pad")
        ?.animate([{ opacity: 0.25 }, { opacity: 1 }], { duration: 420, easing: "ease-out" });
      turnPad(scene.querySelector<HTMLElement>(".pad"), shownPad, body!);
    }, 225);
  };

  // --------------------------------------------------------------- facts

  /** What the card is built for: which games load and which one waits. */
  const installState = () => {
    const { installing } = app.state;
    const now = installing[app.game.id];
    return now && (now.waiting ? atWork(installing).join() : "running");
  };
  let shownInstall: string | undefined;

  // These stay while their content changes. A new pane of glass has to blur
  // what is behind it first, and a new logo has to be unpacked: both blink.
  const kicker = h("div", { class: "kicker" });
  const heading = h("div", { class: "heading" });
  const tagline = h("p", { class: "tagline" });
  const card = h("div", { class: "glass card" });
  const editionLine = h("div", { class: "edition" });
  info.append(kicker, heading, tagline, card, editionLine, h("p", { class: "disclaimer" }, app.text("about.text")));
  let shownLogo: string | undefined;
  let shownWay = "";
  const lasting = [kicker, heading, tagline, card];
  /** Which side of the card is up, where a game has two: the one to play
   *  from, or its demos. Whoever comes to a game finds the first. */
  let shownSide: "play" | "demos" = "play";
  /** The demos that are shown, as long as they are: they keep what is being
   *  done in them while the rest of the card is made anew. */
  let demoSide: { game: string; element: HTMLElement } | null = null;
  const timing = { duration: 280, easing: "cubic-bezier(.25,.7,.35,1)" };

  /** What stays glides to its new place. */
  const glide = (before: number[]) => {
    if (reducedMotion()) return;
    const places = lasting.map((part) => part.getBoundingClientRect().top);
    lasting.forEach((part, i) => {
      const way = before[i]! - places[i]!;
      if (Math.abs(way) > 0.5) part.animate([{ transform: `translateY(${way}px)` }, { transform: "none" }], timing);
    });
  };

  /** Another version was chosen: what is new fades in, and what stays glides
   *  to its new place. */
  const ease = (before: number[]) => {
    if (reducedMotion()) return;
    glide(before);
    for (const part of card.children) part.animate([{ opacity: 0 }, {}], timing);
  };

  /** Turns the card over. */
  const turnTo = (side: "play" | "demos") => {
    if (side === shownSide) return;
    const before = lasting.map((part) => part.getBoundingClientRect().top);
    // The demos get the height of the other side at least, so that nothing
    // moves; with many of them the card grows, and the rest glides.
    card.style.minHeight = side === "demos" ? `${card.offsetHeight}px` : "";
    shownSide = side;
    putInfo();
    glide(before);
  };

  /** The two sides of a card to choose from, like the tabs of index cards. */
  const sideTabs = (recording: boolean): HTMLElement =>
    h(
      "div",
      { class: "card-tabs", role: "tablist" },
      ...(["play", "demos"] as const).map((side) =>
        h(
          "button",
          {
            type: "button",
            role: "tab",
            "aria-selected": String(side === shownSide),
            on: { click: () => turnTo(side) },
          },
          app.text(side === "play" ? "game.play" : "demos.title"),
          side === "demos" && recording && h("i", { class: "rec-light", role: "img", "aria-label": app.text("demos.isOn") }),
        ),
      ),
    );

  /** How a game gets online today, with the way to the people who run it. */
  const onlineNote = ({ text, link, linkText }: NonNullable<Look["online"]>) =>
    h(
      "span",
      {},
      `${app.text(text)} `,
      h("button", { type: "button", class: "link", on: { click: () => void app.openLink(link) } }, app.text(linkText)),
    );
  const putInfo = () => {
    shownInstall = installState();
    const { game } = app;
    const { i18n } = app.state;
    const { look, entry, availability } = game;
    const edition = app.edition(game);
    const logo = app.picture(look.logo);

    const facts: [string, string][] = [];
    const notes: (string | HTMLElement)[] = [];
    const actions: HTMLElement[] = [];
    const installed = app.state.installed[game.id];
    const running = app.state.playing === game.id;
    const installing = app.state.installing[game.id];
    const title = app.state.consoles[game.id];
    const coming = COMING[game.id];
    const program = { name: title?.emulator ?? "" };
    /** What goes into the card between the status and the buttons. */
    const parts: HTMLElement[] = [];
    /** A Windows game elsewhere: Wine runs it. */
    const wine = app.start.build.os !== "windows" && look.windowsOnly === true;
    // The level can be chosen before the game is there: it is then started
    // that way the first time.
    const levels = !installing && !running && app.state.styles.games[game.id] ? styleChoice()
      : !installing && !running && installed && LEVEL_GAMES.includes(game.id) ? levelChoice()
      : !installing && !running && installed && title?.levels ? consoleChoice(title) : null;
    if (installing) {
      actions.push(progress.element);
      progress.update();
      notes.push(
        installing.waiting ? waitingNote(app) : app.text("install.note"),
        title
          ? app.text(title.port ? "console.portThanks" : "console.thanks", program)
          : app.text(wine ? "wine.thanks" : "install.thanks"),
      );
    } else if (installed) {
      if (installed.version) facts.push([app.text("game.yourVersion"), installed.version]);
      if (availability.kind === "available") {
        facts.push([app.text("game.patchedBy"), entry!.maintainer]);
      }
      if (running && app.state.leaving) {
        actions.push(button({ label: app.text("leave.leaving"), disabled: true }));
      } else if (running && app.holdsGame) {
        actions.push(
          button({
            label: app.text("leave.back"),
            icon: "play",
            kind: "primary",
            onClick: () => void returnToGame(),
          }),
          button({ label: app.text("leave.leave"), onClick: () => askToLeave(app) }),
        );
      } else {
        const where = choiceOf(game.id);
        actions.push(
          button({
            label: app.text("game.play"),
            icon: "play",
            kind: "primary",
            disabled: !app.canPlay(game.id),
            onClick: () => void app.play(game.id),
          }),
          ...hdSwitch(app, game.id),
          ...serverButton(),
          ...(where && !title
            ? [
                button({
                  label: app.text(where),
                  disabled: !app.canPlay(game.id),
                  onClick: () => askWhere(app, game.id),
                }),
              ]
            : []),
          ...(installed.extras ?? []).map((extra) =>
            button({
              label: EXTRAS[extra],
              icon: "play",
              disabled: !app.canPlay(game.id),
              onClick: () => void app.play(game.id, null, false, extra),
            }),
          ),
        );
      }
      const onWindows = app.start.build.os === "windows";
      const onMac = app.start.build.os === "macos";
      // While a build of before is played, what is said of that one holds.
      const finished = title?.finished === true && !title.again && !title.former?.used;
      notes.push(
        title && !running
          ? app.text(!title.port ? "console.playText" : finished ? "console.finishedPlayText" : "console.portPlayText", program)
          : app.text(running ? "game.runningText" : installed.complete ? "game.foundText" : "game.incomplete"),
      );
      // Above the keys, where it is seen without scrolling.
      const former = !running && title?.port ? title.former : undefined;
      if (former) {
        notes.push(
          h(
            "span",
            {},
            `${app.text(former.used ? "former.used" : "former.there", { version: former.version })} `,
            h(
              "button",
              { type: "button", class: "link", on: { click: () => void app.chooseFormer(game.id, !former.used) } },
              former.used
                ? app.text("versions.forward", { version: former.newer })
                : app.text("versions.back", { version: former.version }),
            ),
          ),
        );
      }
      const other = !running && app.state.playing;
      if (other) notes.push(app.text("game.otherRuns", { game: app.nameOf(other) }));
      if (installed.complete && !running && !onMac) notes.push(app.wayOut);
      if (title?.menu_key && !running) {
        const key = title.port ? "console.portMenuKey" : "console.menuKey";
        notes.push(app.text(key, { name: title.emulator, key: title.menu_key }));
      }
      if (!running && (game.id === "ps2" || game.id === "dc" || game.id === "ut3ps3")) {
        const held = app.start.build.os === "macos" ? "console.mouseClick" : "console.mouseKeys";
        notes.push([app.text("console.mouse"), game.id === "dc" && app.text(held), game.id === "ut3ps3" && app.text("console.mouseMenus")].filter(Boolean).join(" "));
      }
      if (game.id === "ut3ps3" && !running && onWindows) notes.push(app.text("console.firstStart"));
      if (game.id === "ut3ps3" && !running) notes.push(app.text("console.ps3Keys"));
      if (title?.port && !running) notes.push(app.text(finished ? "console.finishedKeys" : "console.portKeys"));
      if (title?.kept && !running) notes.push(app.text("console.portKept"));
      // Built before Deck16 improved it: it plays as it is, and whoever wants
      // the better one has it built when there is time for that.
      if (title?.again && !running) {
        notes.push(
          h(
            "span",
            {},
            `${app.text(title.finished ? "console.finishedAgainText" : "console.portAgainText")} `,
            h(
              "button",
              { type: "button", class: "link", on: { click: () => app.install(game.id) } },
              app.text(title.finished ? "console.finishedAgain" : "console.portAgain"),
            ),
          ),
        );
      }
      // What the game was made for, and nothing else.
      // Who starts it should know, without having to ask the rating for it.
      if (!running && ratingOf(app, game)?.note === "falls-over") notes.push(app.text("rating.note.falls-over"));
      if (!running && (title?.emulator === "xemu" || game.id === "ut3x360")) notes.push(app.text("console.padOnly"));
      if (wine && !running) notes.push(app.text("wine.text"));
      // Rosetta is slow with the old arithmetic of this game; UT2004 runs
      // on the Mac itself and brings most of its maps along. Not so where
      // Mach9 runs it.
      if (wine && !running && game.id === "ut2003" && ratingOf(app, game)?.note === "translated") {
        notes.push(
          h(
            "span",
            {},
            `${app.text("wine.ut2003")} `,
            h(
              "button",
              { type: "button", class: "link", on: { click: () => app.choose("ut2004", "play") } },
              app.text("wine.ut2004Link"),
            ),
          ),
        );
      }
      if (look.online && !running) notes.push(onlineNote(look.online));
      if (!running && installed.takes_key) {
        notes.push(
          h(
            "button",
            { type: "button", class: "link", on: { click: () => void askKey(app, game.id) } },
            app.text(installed.needs_key ? "key.enter" : "key.change"),
          ),
        );
      }
      if (!running) {
        notes.push(
          h(
            "button",
            { type: "button", class: "link", on: { click: () => askToRemove(app, game.id) } },
            app.text("remove.button"),
          ),
        );
      }
      if (look.extraLink && !installed.extras?.length) {
        const { text, link } = look.extraLink;
        notes.push(
          h(
            "span",
            {},
            `${app.text(text)} `,
            h(
              "button",
              { type: "button", class: "link", on: { click: () => void app.openLink(link) } },
              app.text("xmp.link"),
            ),
          ),
        );
      }
    } else if (coming && !isComplete(title)) {
      // A version for a console that is not here yet: what it is, what is
      // missing, and how well it runs once it is there.
      parts.push(h("p", { class: "about" }, app.text(coming.text)));
      if (title) {
        parts.push(needs(app, title));
        actions.push(
          button({
            label: app.text("console.choose"),
            icon: "download",
            kind: "primary",
            onClick: () => app.chooseConsole(game.id),
          }),
        );
      }
      parts.push(waysHere(app, coming));
      const emulator = coming.ways.windows.with;
      notes.push(
        h(
          "span",
          {},
          title
            ? app.text("console.text", { name: title.emulator })
            : emulator ? app.text("coming.planEmulator", { name: emulator }) : app.text("coming.plan"),
          " ",
          coming.ownDisc && archiveHint(app),
        ),
      );
    } else if (title) {
      actions.push(
        button({
          label: app.text("console.setUp"),
          icon: "download",
          kind: "primary",
          onClick: () => app.install(game.id),
        }),
      );
      notes.push(app.text(!title.port ? "console.setUpText" : title.finished ? "console.finishedSetUpText" : "console.portSetUpText", program));
      if (title.system_software) notes.push(app.text("console.systemSoftware"));
    } else if (availability.kind === "available") {
      const { build } = availability;
      facts.push(
        [app.text("game.patch"), build.version_name],
        [app.text("game.released"), i18n.date(build.released)],
        [app.text("game.patchedBy"), entry!.maintainer],
      );
      if (app.start.installs) parts.push(packageFacts(app, game));
      actions.push(
        button({
          label: app.text("game.install"),
          icon: "download",
          kind: "primary",
          disabled: !app.start.installs,
          onClick: () => void openInstallDialog(app, game),
        }),
        ...serverButton(),
        ...(app.start.installs ? [] : [h("span", { class: "badge" }, app.text("common.later"))]),
      );
      notes.push(
        app.text(
          !app.start.installs
            ? "game.installSoon"
            : entry!.own_disc
              ? "game.installOwn"
              : "game.installText",
          { version: build.version_name },
        ),
      );
      if (build.emulated) notes.push(app.text("game.emulated"));
      if (!build.tested) notes.push(app.text("game.notTested"));
    } else if (availability.kind === "not-in-catalog" && look.fetched) {
      const { size, by, link } = look.fetched;
      actions.push(
        button({
          label: app.text("fetched.install"),
          icon: "download",
          kind: "primary",
          onClick: () => app.install(game.id),
        }),
        button({ label: by, onClick: () => void app.openLink(link) }),
      );
      notes.push(
        app.text("fetched.text", { size: i18n.size(size), name: by }),
        ...(wine ? [app.text("wine.text")] : []),
        ...(look.online ? [onlineNote(look.online)] : []),
      );
    } else if (availability.kind === "not-in-catalog" && look.ownDisc) {
      const { link } = look.ownDisc;
      actions.push(
        button({
          label: app.text("disc.install"),
          icon: "download",
          kind: "primary",
          onClick: () => app.installOwn(game.id),
        }),
      );
      notes.push(
        app.text("disc.text"),
        ...(wine ? [app.text("wine.text")] : []),
        ...(wine ? [] : [h(
          "span",
          {},
          `${app.text("disc.patch")} `,
          h(
            "button",
            { type: "button", class: "link", on: { click: () => void app.openLink(link) } },
            app.text("disc.patchLink"),
          ),
        )]),
        ...(look.online ? [onlineNote(look.online)] : []),
        archiveHint(app),
      );
    } else {
      notes.push(
        availability.kind === "not-in-catalog"
          ? app.text("game.notInCatalogText")
          : look.windowsOnlyText && availability.reason === "windows-only"
            ? app.text(look.windowsOnlyText)
            : (i18n.code("reason", availability.reason, ".text") ?? app.text("reason.not-offered.text")),
      );
    }

    // The user's own game for a console: which file it is, and where.
    if (title?.game && !installing && !running) {
      notes.push(
        h(
          "span",
          {},
          `${app.text("console.yourGame", { name: title.game })} `,
          h(
            "button",
            { type: "button", class: "link", on: { click: () => void app.showGame(game.id) } },
            app.text("console.show"),
          ),
        ),
      );
    }
    const way = `${game.id} ${title?.port ?? ""}`;
    const other = shownWay !== "" && way !== shownWay;
    shownWay = way;
    // Those of a movement still under way count, so that nothing jumps.
    const before = other ? lasting.map((part) => part.getBoundingClientRect().top) : [];
    if (other) lasting.forEach((part) => part.getAnimations().forEach((one) => one.cancel()));

    kicker.replaceChildren(
      [systemOf(game), look.year].filter(Boolean).join(" · "),
      ...(coming ? [h("span", { class: "badge" }, app.text("game.testing"))] : []),
    );
    const wanted = logo ?? `name:${game.name}`;
    if (wanted !== shownLogo) {
      shownLogo = wanted;
      heading.replaceChildren(
        logo ? h("img", { class: "logo", src: logo, alt: game.name, draggable: "false" }) : h("h1", {}, game.name),
      );
    }
    tagline.textContent = look.tagline ? app.text(look.tagline) : "";
    // A game that records its matches has two sides to its card. While it
    // runs or is being set up, there is only what belongs to that.
    const sides = !!installed && !installing && !running && DEMO_GAMES.includes(game.id);
    const recording = sides && app.state.recording[game.id] === true;
    const tabs = sides && sideTabs(recording);
    if (sides && shownSide === "demos") {
      if (demoSide?.game !== game.id || !demoSide.element.isConnected) {
        demoSide = { game: game.id, element: demoRows(app, game.id) };
      }
    } else {
      demoSide = null;
      card.style.minHeight = "";
    }
    const parted: (Node | false | null | undefined)[] = demoSide ? [tabs, demoSide.element] : [
      tabs,
      h("p", { class: `status ${installed ? "available" : availability.kind}` }, statusText(app, game)),
      ratingLine(app, game),
      ...(installed?.extras ?? []).map((extra) => extraRating(app, extra, EXTRAS[extra])),
      facts.length > 0 &&
        h("dl", { class: "facts" }, ...facts.map(([name, value]) => h("div", {}, h("dt", {}, name), h("dd", {}, value)))),
      online,
      ...parts,
      actions.length > 0 && h("div", { class: "actions" }, ...actions),
      // Nobody should record without knowing it.
      recording &&
        h(
          "p",
          { class: "recording" },
          h("i", { class: "rec-light" }),
          h("button", { type: "button", class: "link", on: { click: () => turnTo("demos") } }, app.text("demos.isOn")),
        ),
      levels,
      ...notes.map((note) => h("p", { class: "note" }, note)),
      // One system alone says nothing.
      entry &&
        named(entry.systems.map(({ os }) => os), app.start.build.os).length > 1 &&
        h(
          "p",
          { class: "systems", "aria-label": app.text("game.systems") },
          ...entry.systems.flatMap(({ os, offered }) =>
            os === "unknown" ? [] : [h("span", { class: offered ? "on" : "" }, systemMark(os), h("b", {}, SYSTEMS[os]))],
          ),
        ),
    ];
    // The demos stay where they are: only the tabs above them are new.
    if (demoSide && tabs && card.lastElementChild === demoSide.element) card.firstElementChild?.replaceWith(tabs);
    else card.replaceChildren(...parted.filter((part) => part instanceof Node));
    editionLine.hidden = look.editions.length < 2;
    editionLine.replaceChildren(
      h("span", {}, `${app.text("game.edition")}: ${app.editionTitle(edition)} · ${app.editionOrigin(edition)}`),
      h(
        "button",
        { type: "button", class: "link", on: { click: () => app.go("settings") } },
        app.text("game.editionChange"),
      ),
    );
    if (other) ease(before);
  };

  /** Wherever there is a list of servers, right beside the way to play. */
  const serverButton = (): HTMLElement[] =>
    app.start.server_games.includes(app.game.id)
      ? [button({ label: app.text("game.toServers"), onClick: () => app.go("servers") })]
      : [];

  /**
   * The levels to play at: the game untouched, or one of three starting
   * points. Below them one line on what the chosen one is, and behind the
   * small "i" exactly what it sets.
   */
  const styleChoice = (): HTMLElement => {
    const { game } = app;
    const offer = app.state.styles.games[game.id]!;
    const { tuning } = offer;
    const original = app.styleOf(game.id) === "original";
    const level = original ? "original" : levelOf(offer);
    const choice = segment<Preset | "original" | "">(
      app.text("style.label"),
      [{ value: "original", label: app.text("style.original") }, ...levelChoices(app)],
      level ?? "",
      (value) => {
        if (value === "original" || value === "") {
          app.setStyle(game.id, "original");
          return;
        }
        app.setTuning(game.id, levelTuning(value, tuning));
        app.setStyle(game.id, "remastered");
      },
    );
    const texts: Record<Preset | "original", TextKey> = {
      original: "style.originalText",
      balanced: "style.balancedText",
      maximum: offer.hd_textures ? "style.maximumText" : "style.maximumPlain",
      competitive: "style.competitiveText",
    };
    const exactly = original
      ? app.text("style.originalInfo")
      : tuningLines(app, offer, tuning).join("\n");
    return h(
      "div",
      { class: "levels" },
      h(
        "div",
        { class: "levels-row" },
        choice,
        !original &&
          button({
            label: app.text("style.tune"), icon: "tune", small: true, onClick: () => openRemastered(app, game),
          }),
      ),
      h(
        "p",
        { class: "level-text" },
        app.text(level ? texts[level] : "style.customText"),
        app.state.installed[game.id]?.extras?.includes("xmp") ? ` ${app.text("style.alsoXmp")}` : "",
        h("span", { class: "level-info", role: "img", tabindex: "0", "aria-label": app.text("style.info"), tip: exactly }, "i"),
      ),
    );
  };

  /** The same for the two games that draw by levels of their own. */
  const levelChoice = (): HTMLElement => {
    const { id } = app.game;
    const level = app.state.levels[id] ?? "original";
    return h(
      "div",
      { class: "levels" },
      h("div", { class: "levels-row" }, levelSwitch(app, id)),
      h("p", { class: "level-text" }, app.text(`level.${level}`),
        // UT2004 was measured there: it holds 60 pictures at its best level.
        app.start.modest_graphics && id !== "ut2004" && (level === "original" || level === "maximum") ? ` ${app.text("level.advice")}` : ""),
    );
  };

  /** The same for a game of a console: how finely it is drawn. */
  const consoleChoice = (title: ConsoleTitle): HTMLElement =>
    h(
      "div",
      { class: "levels" },
      h("div", { class: "levels-row" }, consoleSwitch(app, title)),
      h("p", { class: "level-text" }, consoleLevelText(app, title)),
    );

  /** How much is going on online, from the list that is there anyway. */
  const putOnline = async () => {
    const { id } = app.game;
    online.hidden = true;
    if (!app.start.server_games.includes(id)) return;
    const { servers, fetched } = await storedServers(id);
    if (id !== app.game.id || !fetched || Date.now() / 1000 - fetched > 30 * 60) return;
    const busy = servers.filter(({ players }) => players > 0);
    const people = busy.reduce((sum, { players }) => sum + players, 0);
    if (people < 10) return;
    online.textContent = app.text("game.online", { people, busy: busy.length });
    online.hidden = false;
  };

  // ---------------------------------------------------------------- life

  const follow = (event: PointerEvent) => motion?.follow(event);
  let resizeTimer = 0;
  const resized = () => {
    clearTimeout(resizeTimer);
    resizeTimer = window.setTimeout(putBox, 200);
  };
  document.addEventListener("pointermove", follow);
  addEventListener("resize", resized);
  const calm = getBored(
    () => body,
    () => motion?.resting === true && !document.querySelector("dialog[open]"),
  );
  putWays();
  putInfo();
  void putOnline();

  return {
    element,
    shown: () => {
      putBox();
      if (!reducedMotion()) {
        preparePads(app.games.map(({ look }) => look.pad.picture));
        const shown = app.game.look.pad;
        void holdSteps(app, [shown, ...app.games.map(({ look }) => look.pad).filter((pad) => pad !== shown)]);
      }
    },
    update: (_, changed) => {
      if (["game", "installed", "consoles", "turning", "playing", "leaving", "installing"].some((part) => changed.has(part as "game"))) putWays();
      if (changed.has("game") || changed.has("boxes")) {
        if (changed.has("game")) shownSide = "play";
        swapBox();
        putInfo();
        // What was read of the game before says nothing about where this one
        // begins.
        if (changed.has("game")) info.scrollTop = 0;
        void putOnline();
      } else if (["installed", "consoles", "playing", "leaving", "styles", "levels", "recording"].some((part) => changed.has(part as "styles"))) putInfo();
      else if (changed.has("installing")) {
        // Built anew only when it begins or ends, not with every step.
        if (installState() !== shownInstall) putInfo();
        else progress.update();
      }
    },
    destroy: () => {
      document.removeEventListener("pointermove", follow);
      removeEventListener("resize", resized);
      clearTimeout(resizeTimer);
      clearTimeout(turn);
      calm();
      clearTimeout(lightTimer);
      stopLight();
      motion?.destroy();
    },
  };
}
