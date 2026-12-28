import type { Face } from '../api/Face';

/** The sticker colors. Nothing else on the page uses them. */
export const COLORS: Readonly<Record<Face, string>> = {
  U: '#f4f2ec',
  R: '#c8202f',
  F: '#1f9d55',
  D: '#f7d02c',
  L: '#ff8a1f',
  B: '#2458c5',
};

export const COLOR_NAMES: Readonly<Record<Face, string>> = {
  U: 'White',
  R: 'Red',
  F: 'Green',
  D: 'Yellow',
  L: 'Orange',
  B: 'Blue',
};

export const FACE_NAMES: Readonly<Record<Face, string>> = {
  U: 'Up',
  R: 'Right',
  F: 'Front',
  D: 'Down',
  L: 'Left',
  B: 'Back',
};

/** Letter color with enough contrast on each sticker. */
export const LETTER_COLORS: Readonly<Record<Face, string>> = {
  U: '#1b1a18',
  R: '#ffffff',
  F: '#0b0b0a',
  D: '#1b1a18',
  L: '#1b1a18',
  B: '#ffffff',
};
