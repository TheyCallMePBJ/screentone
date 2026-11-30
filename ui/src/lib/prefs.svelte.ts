// Reader preferences, kept per viewer in localStorage.

export type ReaderMode = 'strip' | 'paged';
export type Direction = 'ltr' | 'rtl';
export type Spread = 'single' | 'double';
export type Fit = 'height' | 'width' | 'original';

interface Prefs {
  mode: ReaderMode;
  direction: Direction;
  spread: Spread;
  fit: Fit;
  /** Maximum strip width in pixels (0 = full window). */
  stripWidth: number;
  /** Gap between strip pages in pixels. */
  stripGap: number;
}

const KEY = 'screentone.reader';
const defaults: Prefs = {
  mode: 'strip',
  direction: 'rtl',
  spread: 'single',
  fit: 'height',
  stripWidth: 900,
  stripGap: 0,
};

function load(): Prefs {
  try {
    const raw = localStorage.getItem(KEY);
    if (raw) return { ...defaults, ...JSON.parse(raw) };
  } catch {
    // Storage unavailable or corrupt: use defaults.
  }
  return { ...defaults };
}

export const prefs: Prefs = $state(load());

$effect.root(() => {
  $effect(() => {
    const json = JSON.stringify(prefs);
    try {
      localStorage.setItem(KEY, json);
    } catch {
      // Not persisted; the preferences still apply for this session.
    }
  });
});
