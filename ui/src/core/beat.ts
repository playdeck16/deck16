// SPDX-License-Identifier: GPL-3.0-only

// Turns the spectrum of the music that plays into a few bars. Each band is
// held against how loud and how quiet it was lately: an old module and a loud recording
// then move the bars alike, and a beat stands out of what sounds on.

/** The bands of the bars, in hertz: the drum first, the cymbals last. */
const BANDS = [
  [40, 140],
  [140, 500],
  [500, 2200],
  [2200, 9000],
] as const;

/** How many bars there are. */
export const BARS = BANDS.length;

/** At least so far apart, in decibels, are a bar that is up and one that is
 *  down: a tone that only trembles does not make it jump. */
const RANGE = 7;
/** Quieter than this is silence, in decibels. */
const SILENCE = -70;
/** How fast what was loudest and what was quietest is forgotten, in decibels
 *  a second. */
const FORGET = 4;
/** How long a bar takes to rise and to fall, in seconds. */
const RISE = 0.02;
const FALL = 0.13;

export class Beat {
  /** How high each bar stands, from 0 to 1. */
  readonly bars: number[] = BANDS.map(() => 0);
  #loudest: number[] = BANDS.map(() => SILENCE);
  #quietest: number[] = BANDS.map(() => 0);

  /**
   * Takes in the spectrum, in decibels for each `step` hertz, `seconds`
   * after the last one.
   */
  hear(spectrum: Float32Array, step: number, seconds: number): void {
    BANDS.forEach(([from, to], band) => {
      let power = 0;
      const last = Math.min(spectrum.length - 1, Math.floor(to / step));
      for (let i = Math.ceil(from / step); i <= last; i += 1) power += 10 ** (spectrum[i]! / 10);
      const loud = Math.max(SILENCE, 10 * Math.log10(power));
      const loudest = Math.max(loud, this.#loudest[band]! - FORGET * seconds);
      this.#loudest[band] = loudest;
      const quietest = Math.min(loud, this.#quietest[band]! + FORGET * seconds);
      this.#quietest[band] = quietest;
      const range = Math.max(RANGE, loudest - quietest);
      // Squared: music is near its loudest most of the time, and a beat would
      // hardly show.
      const height = loud > SILENCE ? Math.max(0, 1 - (loudest - loud) / range) ** 2 : 0;
      const now = this.bars[band]!;
      this.bars[band] = now + (height - now) * (1 - Math.exp(-seconds / (height > now ? RISE : FALL)));
    });
  }
}
