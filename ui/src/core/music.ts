// SPDX-License-Identifier: GPL-3.0-only

// Plays the music of the user's own games: tracker modules through
// libopenmpt in an audio worklet, recordings through the web view itself.
// Nothing of it comes with Deck16; the core hands out the files the user's
// installation has. The start screen has a title of its own, which the core
// fetches once from the game's download if the game is not here.

import worklet from "virtual:openmpt-worklet";

import { artAddress } from "./bridge.ts";
import { soundtrack, startTheme } from "./commands.ts";
import type { Soundtrack, Track } from "./types.ts";

/** The games whose music Deck16 knows, in the order of the menu. */
export const MUSIC_GAMES = ["unreal", "ut99", "uc", "ut2003", "unreal2", "ut2004", "uc2", "ut3", "ut4"] as const;

export interface MusicState {
  /** Every game with music that can be played here. */
  lists: readonly Soundtrack[];
  game: string | null;
  /** The track among those of the game that can be played. */
  index: number;
  playing: boolean;
  /** The track is being fetched. */
  waiting: boolean;
  volume: number;
  muted: boolean;
}

type Listener = (state: Readonly<MusicState>) => void;

/** What of a game's music can be played. */
export const playable = (list: Soundtrack): Track[] => list.tracks.filter((track) => track.number !== undefined);

/** Quieter than this counts as silence: about -60 dB. */
const SILENT = 0.001;

/**
 * Where a recording can be heard, in seconds: some begin or end with long
 * silence, made to go with a film in the game, such as UT2004's intro.
 */
export function audible(buffer: AudioBuffer): [number, number] {
  const channels = Array.from({ length: buffer.numberOfChannels }, (_, i) => buffer.getChannelData(i));
  const loud = (at: number) => channels.some((samples) => Math.abs(samples[at]!) > SILENT);
  let first = 0;
  while (first < buffer.length && !loud(first)) first += 1;
  let last = buffer.length - 1;
  while (last > first && !loud(last)) last -= 1;
  if (first >= last) return [0, buffer.duration];
  // A breath before and after, so that nothing is cut.
  const margin = 0.15 * buffer.sampleRate;
  return [Math.max(0, first - margin) / buffer.sampleRate, Math.min(buffer.length, last + margin) / buffer.sampleRate];
}

/** A recording that plays, in one part or in several after each other. */
interface Stream {
  turn: number;
  /** Each part as it came, not yet decoded. */
  parts: ArrayBuffer[];
  buffers: (Promise<AudioBuffer> | undefined)[];
  /** How long each part is heard, and where in it that begins. */
  lengths: number[];
  starts: number[];
  part: number;
  /** The time of the sound when the part that plays was at its start. */
  zero: number;
}

/** How long an Ogg Vorbis recording is, from its last page; 0 if unknown. */
export function oggSeconds(bytes: ArrayBuffer): number {
  const view = new DataView(bytes);
  const at = (offset: number, text: string) => [...text].every((c, i) => view.getUint8(offset + i) === c.charCodeAt(0));
  let rate = 0;
  for (let i = 0; i + 16 < view.byteLength && i < 512; i += 1) {
    if (view.getUint8(i) === 1 && at(i + 1, "vorbis")) {
      rate = view.getUint32(i + 12, true);
      break;
    }
  }
  for (let i = view.byteLength - 27; i >= 0 && rate > 0; i -= 1) {
    if (at(i, "OggS")) return Number(view.getBigInt64(i + 6, true)) / rate;
  }
  return 0;
}

export class Music {
  #state: MusicState;
  #listeners = new Set<Listener>();
  #context: AudioContext | null = null;
  #gain: GainNode | null = null;
  /** Listens to the tracks beside their way to the speakers, before the volume. */
  #sound: AnalyserNode | null = null;
  #modules: Promise<AudioWorkletNode> | null = null;
  #worklet: Promise<void> | null = null;
  #source: AudioBufferSourceNode | null = null;
  /** The recording that plays, if one does. */
  #stream: Stream | null = null;
  /** Where the module that plays is, and how long it is, in seconds. */
  #modulePosition = 0;
  /** The place the track is being moved to. Until it is there, that is where
   *  it is shown: the old place would make the bar jump back for a moment. */
  #going: { to: number; since: number } | null = null;
  #moduleLength = 0;
  /** Counts the tracks started; what belongs to an older one is ignored. */
  #turn = 0;
  /** Ends the loading of a track nobody waits for any more. */
  #loading: AbortController | null = null;
  /** Tracks that failed one after the other: past all, it stops. */
  #failed = 0;
  /** The last track the worklet said is over. */
  #over = -1;
  /** A track is there, paused with the whole sound. */
  #held = false;
  /** Where to go on once the sound has been made anew while paused. */
  #resumeAt: { at: number; length: number } | null = null;
  #renewing = 0;
  /** The start screen's title, looping on a node of its own. */
  #theme: { node: AudioWorkletNode; fade: GainNode } | null = null;
  /** The start screen wants its title: counts the wishes, as `#turn`. */
  #themeTurn = 0;
  #themeWanted = false;
  /** Whether the title can be played, once asked. */
  #themeThere: Promise<boolean> | null = null;

  constructor(volume: number, muted: boolean) {
    this.#state = { lists: [], game: null, index: 0, playing: false, waiting: false, volume, muted };
  }

  get state(): Readonly<MusicState> {
    return this.#state;
  }

  subscribe(listener: Listener): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  #set(changes: Partial<MusicState>): void {
    this.#state = { ...this.#state, ...changes };
    for (const listener of [...this.#listeners]) listener(this.#state);
  }

  /** Looks again which games are here. Keeps playing what plays. */
  async refresh(): Promise<void> {
    const found = await Promise.all(MUSIC_GAMES.map((game) => soundtrack(game).catch(() => null)));
    const lists = found.filter((list): list is Soundtrack => list !== null && playable(list).length > 0);
    const game = lists.some((list) => list.game === this.#state.game) ? this.#state.game : (lists[0]?.game ?? null);
    this.#set({ lists, game, index: game === this.#state.game ? this.#state.index : 0 });
  }

  /** What of the tracks is heard right now, to be shown. */
  get sound(): AnalyserNode | null {
    return this.#sound;
  }

  /** The list of the chosen game. */
  get list(): Soundtrack | null {
    return this.#state.lists.find((list) => list.game === this.#state.game) ?? null;
  }

  get track(): Track | null {
    const list = this.list;
    return list ? (playable(list)[this.#state.index] ?? null) : null;
  }

  /** Plays track `index` of a game's playable music, from a place in it. */
  async play(game: string, index: number, from = 0): Promise<void> {
    const list = this.#state.lists.find((one) => one.game === game);
    const tracks = list ? playable(list) : [];
    const track = tracks[index];
    if (!track || track.number === undefined) return;
    const turn = (this.#turn += 1);
    this.#loading?.abort();
    const { signal } = (this.#loading = new AbortController());
    this.#resumeAt = null;
    this.#halt();
    this.#endTheme(0.4);
    this.#set({ game, index, playing: true, waiting: true });
    try {
      const context = this.#ready();
      if (context.state === "suspended") await context.resume();
      const count = track.parts ?? 1;
      const parts = await Promise.all(
        Array.from({ length: count }, (_, part) =>
          fetch(artAddress(`music/${game}/${track.number}${count > 1 ? `/${part}` : ""}`), { signal }).then((answer) => {
            if (!answer.ok) throw new Error(`no music: ${answer.status}`);
            return answer.arrayBuffer();
          }),
        ),
      );
      if (turn !== this.#turn) return;
      if (track.kind === "module") {
        const node = await this.#moduleNode();
        if (turn !== this.#turn) return;
        this.#modulePosition = 0;
        this.#moduleLength = 0;
        this.#going = null;
        const [bytes] = parts;
        node.port.postMessage({ cmd: "play", val: bytes }, [bytes!]);
        if (from > 0) node.port.postMessage({ cmd: "setPos", val: from });
      } else {
        const stream: Stream = { turn, parts, buffers: [], lengths: [], starts: [], part: 0, zero: 0 };
        if (count === 1) {
          // One recording: what can be heard of it.
          const buffer = await this.#decode(stream, 0);
          const [from, to] = audible(buffer);
          stream.starts = [from];
          stream.lengths = [to - from];
        } else {
          stream.starts = parts.map(() => 0);
          stream.lengths = parts.map((bytes) => oggSeconds(bytes));
        }
        if (turn !== this.#turn) return;
        this.#stream = stream;
        if (from > 0) await this.seek(from);
        else await this.#startPart(stream, 0, 0);
      }
      this.#failed = 0;
      this.#set({ waiting: false });
    } catch {
      if (turn === this.#turn) this.#broken();
    }
  }

  /** Plays, or pauses what plays. Starts the chosen game's music. */
  async toggle(): Promise<void> {
    if (this.#state.playing) return this.pause();
    if (this.#context && this.#held) {
      this.#held = false;
      this.#endTheme(0.4);
      await this.#context.resume();
      this.#set({ playing: true });
      return;
    }
    const game = this.#state.game;
    if (game) await this.play(game, this.#state.index, this.#resumeAt?.at ?? 0);
  }

  /**
   * The sound goes another way than before, such as through headphones that
   * changed to the sound of a telephone. The web view then plays on without
   * anything to be heard: everything is made anew, and goes on where it was.
   * Such a change comes in several steps, so it waits for the last one.
   */
  renew(): void {
    clearTimeout(this.#renewing);
    this.#renewing = window.setTimeout(() => void this.#renew(), 800);
  }

  async #renew(): Promise<void> {
    const old = this.#context;
    if (!old) return;
    const now = this.progress();
    const { playing, game, index } = this.#state;
    const held = this.#held;
    const theme = this.#theme !== null;
    this.#turn += 1;
    this.#stopSource();
    this.#stream = null;
    this.#held = false;
    this.#theme = null;
    this.#modules = this.#worklet = null;
    this.#modulePosition = this.#moduleLength = 0;
    this.#context = this.#gain = this.#sound = null;
    void old.close().catch(() => undefined);
    if (playing && game) await this.play(game, index, now?.at);
    else if (held) this.#resumeAt = now;
    if (theme) await this.startTheme();
  }

  /** Where the track that plays is, and how long it is, in seconds. */
  progress(): { at: number; length: number } | null {
    const context = this.#context;
    if (!this.#state.playing && this.#resumeAt) return this.#resumeAt;
    if (!context || (!this.#state.playing && !this.#held)) return null;
    const stream = this.#stream;
    if (stream) {
      const before = stream.lengths.slice(0, stream.part).reduce((sum, length) => sum + length, 0);
      const here = Math.min(Math.max(0, context.currentTime - stream.zero), stream.lengths[stream.part] ?? 0);
      return { at: this.#going?.to ?? before + here, length: stream.lengths.reduce((sum, length) => sum + length, 0) };
    }
    if (this.#moduleLength > 0) return { at: Math.min(this.#modulePosition, this.#moduleLength), length: this.#moduleLength };
    return null;
  }

  /** Goes to a place in the track that plays. */
  async seek(seconds: number): Promise<void> {
    if (!this.#state.playing && this.#resumeAt) {
      this.#resumeAt = { ...this.#resumeAt, at: Math.max(0, seconds) };
      return;
    }
    const stream = this.#stream;
    if (stream) {
      let part = 0;
      let at = Math.max(0, seconds);
      while (part < stream.lengths.length - 1 && at >= stream.lengths[part]!) {
        at -= stream.lengths[part]!;
        part += 1;
      }
      const going = (this.#going = { to: Math.max(0, seconds), since: performance.now() });
      try {
        await this.#startPart(stream, part, Math.min(at, Math.max(0, stream.lengths[part]! - 0.05)));
      } finally {
        if (this.#going === going) this.#going = null;
      }
      return;
    }
    if (this.#moduleLength > 0 && this.#modules) {
      const node = await this.#modules;
      this.#modulePosition = Math.max(0, seconds);
      this.#going = { to: this.#modulePosition, since: performance.now() };
      node.port.postMessage({ cmd: "setPos", val: this.#modulePosition });
    }
  }

  pause(): void {
    this.#endTheme(0.3);
    if (!this.#state.playing) return;
    this.#held = true;
    void this.#context?.suspend();
    this.#set({ playing: false });
  }

  /**
   * The start screen's title: one piece, over and over, slowly louder at
   * first. Not while a track the user chose plays.
   */
  async startTheme(): Promise<void> {
    const turn = (this.#themeTurn += 1);
    this.#themeWanted = true;
    if (this.#theme || this.#state.playing) return;
    this.#themeThere ??= startTheme().catch(() => false);
    if (!(await this.#themeThere)) {
      this.#themeThere = null;
      return;
    }
    try {
      const bytes = await fetch(artAddress("music/theme")).then((answer) => {
        if (!answer.ok) throw new Error(`no title: ${answer.status}`);
        return answer.arrayBuffer();
      });
      if (turn !== this.#themeTurn || !this.#themeWanted || this.#theme || this.#state.playing) return;
      const context = this.#ready();
      // A paused track would sound again with the whole sound: it ends.
      if (this.#held) {
        this.#held = false;
        this.#halt();
      }
      this.#awake(context);
      await this.#loaded(context);
      if (turn !== this.#themeTurn || !this.#themeWanted || this.#theme) return;
      const node = new AudioWorkletNode(context, "libopenmpt-processor", {
        numberOfInputs: 0,
        numberOfOutputs: 1,
        outputChannelCount: [2],
      });
      node.port.postMessage({ cmd: "config", val: { repeatCount: -1, stereoSeparation: 100, interpolationFilter: 0 } });
      const fade = context.createGain();
      fade.gain.setValueAtTime(0, context.currentTime);
      fade.gain.linearRampToValueAtTime(1, context.currentTime + 1.5);
      node.connect(fade).connect(this.#gain!);
      node.port.postMessage({ cmd: "play", val: bytes }, [bytes]);
      this.#theme = { node, fade };
    } catch {
      // Without the title the start screen is quiet, as before.
    }
  }

  /** The start screen is left: its title fades away. */
  stopTheme(): void {
    this.#themeTurn += 1;
    this.#themeWanted = false;
    this.#endTheme(1.2);
  }

  #endTheme(seconds: number): void {
    const theme = this.#theme;
    const context = this.#context;
    if (!theme || !context) return;
    this.#theme = null;
    const now = context.currentTime;
    theme.fade.gain.cancelScheduledValues(now);
    theme.fade.gain.setValueAtTime(theme.fade.gain.value, now);
    theme.fade.gain.linearRampToValueAtTime(0, now + seconds);
    window.setTimeout(() => {
      theme.node.port.postMessage({ cmd: "stop" });
      theme.node.disconnect();
      theme.fade.disconnect();
    }, seconds * 1000 + 100);
  }

  /**
   * Starts the sound. Without a click or a key first the web view may keep
   * it asleep: then the first one wakes it.
   */
  #awake(context: AudioContext): void {
    void context.resume().catch(() => undefined);
    window.setTimeout(() => {
      if (context.state === "running") return;
      const wake = () => {
        if (this.#theme || this.#state.playing) void context.resume();
        for (const type of ["pointerdown", "keydown"]) window.removeEventListener(type, wake, true);
      };
      for (const type of ["pointerdown", "keydown"]) window.addEventListener(type, wake, true);
    }, 300);
  }

  /** The player of modules, loaded once for every node. */
  #loaded(context: AudioContext): Promise<void> {
    this.#worklet ??= context.audioWorklet.addModule(worklet);
    return this.#worklet;
  }

  next(): Promise<void> {
    return this.#step(1);
  }

  previous(): Promise<void> {
    return this.#step(-1);
  }

  setVolume(volume: number): void {
    this.#set({ volume: Math.min(1, Math.max(0, volume)) });
    this.#level();
  }

  toggleMute(): void {
    this.#set({ muted: !this.#state.muted });
    this.#level();
  }

  async #step(by: number): Promise<void> {
    const list = this.list;
    if (!list) return;
    const count = playable(list).length;
    await this.play(list.game, (this.#state.index + by + count) % count);
  }

  #ended(): void {
    if (this.#state.playing) void this.next();
  }

  /** The track could not be played: the next one, unless none can. */
  #broken(): void {
    this.#failed += 1;
    const count = this.list ? playable(this.list).length : 0;
    if (this.#failed >= count) {
      this.#failed = 0;
      this.#halt();
      this.#set({ playing: false, waiting: false });
      return;
    }
    void this.next();
  }

  /** A part of a recording, decoded once it is wanted. */
  #decode(stream: Stream, part: number): Promise<AudioBuffer> {
    const context = this.#ready();
    stream.buffers[part] ??= context.decodeAudioData(stream.parts[part]!.slice(0));
    return stream.buffers[part];
  }

  /** Plays part `part` of a recording from `offset` seconds on. */
  async #startPart(stream: Stream, part: number, offset: number): Promise<void> {
    const buffer = await this.#decode(stream, part);
    if (stream !== this.#stream || stream.turn !== this.#turn) return;
    const context = this.#context!;
    this.#stopSource();
    const source = context.createBufferSource();
    source.buffer = buffer;
    source.connect(this.#gain!);
    source.connect(this.#sound!);
    const begin = stream.starts[part]! + offset;
    const length = Math.min(stream.lengths[part]! - offset, buffer.duration - begin);
    source.onended = () => {
      if (this.#source !== source || this.#stream !== stream) return;
      if (part + 1 < stream.parts.length) void this.#startPart(stream, part + 1, 0).catch(() => this.#broken());
      else this.#ended();
    };
    source.start(0, begin, Math.max(0, length));
    this.#source = source;
    stream.part = part;
    stream.zero = context.currentTime - offset;
    // The next part ready in time, the ones before let go.
    if (part + 1 < stream.parts.length) void this.#decode(stream, part + 1).catch(() => undefined);
    stream.buffers.forEach((_, at) => {
      if (at < part) stream.buffers[at] = undefined;
    });
  }

  /** Where a module says it is. Said before it was moved, that is over. */
  #movedTo(seconds: number): void {
    const going = this.#going;
    if (going && Math.abs(seconds - going.to) > 4 && performance.now() - going.since < 1000) return;
    this.#going = null;
    this.#modulePosition = seconds;
  }

  #stopSource(): void {
    if (!this.#source) return;
    this.#source.onended = null;
    this.#source.stop();
    this.#source.disconnect();
    this.#source = null;
  }

  /** Stops whatever sounds, without changing what is chosen. */
  #halt(): void {
    this.#held = false;
    this.#stream = null;
    this.#modulePosition = 0;
    this.#moduleLength = 0;
    this.#going = null;
    this.#stopSource();
    void this.#modules?.then((node) => node.port.postMessage({ cmd: "stop" }));
  }

  #ready(): AudioContext {
    if (!this.#context) {
      this.#context = new AudioContext();
      this.#gain = this.#context.createGain();
      this.#gain.connect(this.#context.destination);
      this.#sound = this.#context.createAnalyser();
      this.#sound.smoothingTimeConstant = 0;
      this.#level();
    }
    return this.#context;
  }

  #level(): void {
    if (this.#gain) this.#gain.gain.value = this.#state.muted ? 0 : this.#state.volume ** 2;
  }

  #moduleNode(): Promise<AudioWorkletNode> {
    const context = this.#ready();
    this.#modules ??= this.#loaded(context).then(() => {
      const node = new AudioWorkletNode(context, "libopenmpt-processor", {
        numberOfInputs: 0,
        numberOfOutputs: 1,
        outputChannelCount: [2],
      });
      // Once through: the next track follows, as in a playlist.
      node.port.postMessage({ cmd: "config", val: { repeatCount: 0, stereoSeparation: 100, interpolationFilter: 0 } });
      node.port.onmessage = ({ data }: MessageEvent<{ cmd: string; pos?: number; meta?: { dur?: number } }>) => {
        if (data.cmd === "pos") this.#movedTo(data.pos ?? 0);
        if (data.cmd === "meta") this.#moduleLength = data.meta?.dur ?? 0;
        if (data.cmd !== "end" && data.cmd !== "err") return;
        node.port.postMessage({ cmd: "stop" });
        // The worklet says it more than once; only the first counts.
        if (this.#over === this.#turn) return;
        this.#over = this.#turn;
        if (data.cmd === "end") this.#ended();
        else this.#broken();
      };
      node.connect(this.#gain!);
      node.connect(this.#sound!);
      return node;
    });
    return this.#modules;
  }
}
