// SPDX-License-Identifier: GPL-3.0-only

// The one place that holds the state. Views read it and say what they want
// changed; they are told when something did change.

export type Listener<S> = (state: Readonly<S>, changed: ReadonlySet<keyof S>) => void;

export class Store<S extends object> {
  #state: S;
  #listeners = new Set<Listener<S>>();

  constructor(initial: S) {
    this.#state = initial;
  }

  get state(): Readonly<S> {
    return this.#state;
  }

  /** Changes values and tells everyone, unless nothing is different. */
  set(changes: Partial<S>): void {
    const changed = new Set<keyof S>();
    for (const key of Object.keys(changes) as (keyof S)[]) {
      if (!Object.is(this.#state[key], changes[key])) changed.add(key);
    }
    if (changed.size === 0) return;
    this.#state = { ...this.#state, ...changes };
    for (const listener of [...this.#listeners]) listener(this.#state, changed);
  }

  /** Returns the function that ends the subscription. */
  subscribe(listener: Listener<S>): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }
}
