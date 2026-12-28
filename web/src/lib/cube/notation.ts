// Reads turns as people write them, to check them while they are typed.
// The server reads the text again and has the last word.
import type { Face } from '../api/Face';
import { FACES, isFace, OPPOSITE, writeTurn, type Turn } from './cube.ts';

export interface Mistake {
  /** Characters from the start of the text, and how many are wrong. */
  at: number;
  length: number;
  message: string;
}

/** Which faces end up on top and in front, if the text rotated the whole cube. */
export interface Hold {
  up: Face;
  front: Face;
}

export type Parsed =
  | { ok: true; turns: Turn[]; hold: Hold | null }
  | { ok: false; mistake: Mistake };

type Axis = 'x' | 'y' | 'z';
type Quarters = 1 | 2 | 3;
interface Move {
  symbol: string;
  quarters: Quarters;
}

const MAX_TURNS = 500;
const PRIME = /['’‘′´`i]/;

/** Where each face's content comes from when the whole cube rotates like R, U or F. */
const ROTATIONS: Record<Axis, Partial<Record<Face, Face>>> = {
  x: { U: 'F', B: 'U', D: 'B', F: 'D' },
  y: { L: 'F', B: 'L', R: 'B', F: 'R' },
  z: { R: 'U', D: 'R', L: 'D', U: 'L' },
};

/** A wide turn is the opposite face turned, seen from a cube that rotated along. */
const WIDE: Record<Face, [Axis, Quarters]> = {
  R: ['x', 1],
  L: ['x', 3],
  U: ['y', 1],
  D: ['y', 3],
  F: ['z', 1],
  B: ['z', 3],
};

/** A slice is both outer faces turned the other way, plus a rotation. */
const SLICES: Record<string, { turns: [Face, Quarters][]; rotation: [Axis, Quarters] }> = {
  M: { turns: [['R', 1], ['L', 3]], rotation: ['x', 3] },
  E: { turns: [['U', 1], ['D', 3]], rotation: ['y', 3] },
  S: { turns: [['F', 3], ['B', 1]], rotation: ['z', 1] },
};

class NotationMistake extends Error {
  readonly at: number;
  readonly length: number;
  constructor(at: number, length: number, message: string) {
    super(message);
    this.at = at;
    this.length = length;
  }
}

class Reader {
  private pos = 0;
  private readonly text: string;
  constructor(text: string) {
    this.text = text;
  }

  sequence(openedAt: number | null): Move[] {
    const moves: Move[] = [];
    for (;;) {
      while (/[\s,]/.test(this.text[this.pos] ?? '')) this.pos++;
      const c = this.text[this.pos];
      if (c === undefined) {
        if (openedAt !== null) throw new NotationMistake(openedAt, 1, 'This bracket is never closed.');
        return moves;
      }
      if (c === ')') {
        if (openedAt === null) throw new NotationMistake(this.pos, 1, 'This bracket was never opened.');
        this.pos++;
        return moves;
      }
      if (c === '(') moves.push(...this.group());
      else moves.push(this.move(c));
      if (moves.length > MAX_TURNS) throw new NotationMistake(0, this.pos, `That's more than ${MAX_TURNS} turns.`);
    }
  }

  private group(): Move[] {
    const start = this.pos++;
    const inner = this.sequence(start);
    const digits = /^\d+/.exec(this.text.slice(this.pos))?.[0] ?? '';
    const times = digits === '' ? 1 : Number(digits);
    if (times === 0 || inner.length * times > MAX_TURNS) {
      const message = times === 0 ? 'A bracket needs at least one repeat.' : `That's more than ${MAX_TURNS} turns.`;
      throw new NotationMistake(this.pos, digits.length, message);
    }
    this.pos += digits.length;
    return Array.from({ length: times }, () => inner).flat();
  }

  private move(letter: string): Move {
    const start = this.pos++;
    let symbol = letter;
    if (isFace(letter) && this.text[this.pos] === 'w') {
      this.pos++;
      symbol = letter.toLowerCase();
    } else if (!isFace(letter) && !/[MESxyzurfdlb]/.test(letter)) {
      const upper = letter.toUpperCase();
      const lower = letter.toLowerCase();
      const meant = /[MES]/.test(upper) ? upper : /[xyz]/.test(lower) ? lower : null;
      const hint = meant ? ` Did you mean ${meant}?` : ' Use U, D, L, R, F or B.';
      throw new NotationMistake(start, 1, `“${letter}” isn't a turn.${hint}`);
    }
    let quarters = 1;
    const digits = /^\d+/.exec(this.text.slice(this.pos))?.[0];
    if (digits !== undefined) {
      if (!/^[123]$/.test(digits)) {
        throw new NotationMistake(start, this.pos - start + digits.length, `A turn can't end in ${digits}. Use 2 for a half turn.`);
      }
      quarters = Number(digits);
      this.pos++;
    }
    if (PRIME.test(this.text[this.pos] ?? '')) {
      quarters = 4 - quarters;
      this.pos++;
    }
    return { symbol, quarters: quarters as Quarters };
  }
}

function toFaceTurns(moves: Move[]): { turns: Turn[]; hold: Hold | null } {
  // Which face of the machine sits where the writer now sees each face.
  let frame = Object.fromEntries(FACES.map((f) => [f, f])) as Record<Face, Face>;
  const turns: Turn[] = [];
  const turn = (face: Face, quarters: number) => {
    const q = quarters % 4;
    if (q !== 0) turns.push({ face: frame[face], quarters: q as Quarters });
  };
  const rotate = (axis: Axis, quarters: number) => {
    for (let n = 0; n < quarters % 4; n++) {
      const old = frame;
      frame = { ...old };
      for (const [to, from] of Object.entries(ROTATIONS[axis])) frame[to as Face] = old[from];
    }
  };
  for (const { symbol, quarters } of moves) {
    const wide = symbol.toUpperCase();
    const slice = SLICES[symbol];
    if (isFace(symbol)) {
      turn(symbol, quarters);
    } else if (slice) {
      for (const [face, q] of slice.turns) turn(face, q * quarters);
      rotate(slice.rotation[0], slice.rotation[1] * quarters);
    } else if (isFace(wide)) {
      turn(OPPOSITE[wide], quarters);
      rotate(WIDE[wide][0], WIDE[wide][1] * quarters);
    } else {
      rotate(symbol as Axis, quarters);
    }
  }
  const turned = frame.U !== 'U' || frame.F !== 'F';
  return { turns, hold: turned ? { up: frame.U, front: frame.F } : null };
}

export function parseNotation(text: string): Parsed {
  try {
    return { ok: true, ...toFaceTurns(new Reader(text).sequence(null)) };
  } catch (e) {
    if (e instanceof NotationMistake) {
      return { ok: false, mistake: { at: e.at, length: Math.max(1, e.length), message: e.message } };
    }
    throw e;
  }
}

/** A turn for reading on screen, with a real prime mark. */
export const pretty = (turn: string): string => turn.replace("'", '′');

/** A turn for a screen reader. */
export function spoken(turn: Turn): string {
  const how = { 1: 'clockwise', 2: 'half turn', 3: 'counterclockwise' }[turn.quarters];
  return `${{ U: 'Up', R: 'Right', F: 'Front', D: 'Down', L: 'Left', B: 'Back' }[turn.face]} ${how}`;
}

export const writeTurns = (turns: readonly Turn[]): string => turns.map(writeTurn).join(' ');
