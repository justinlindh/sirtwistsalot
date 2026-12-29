import { describe, expect, it } from 'vitest';
import { applyTurns, between, FACES, inverse, SOLVED, type Turn } from '../src/lib/cube/cube';
import { checkCube, CORNERS, EDGES } from '../src/lib/cube/check';
import { parseNotation, pretty, writeTurns } from '../src/lib/cube/notation';
import { schemeOf, toMachine, toUsual, USUAL, WAYS } from '../src/lib/cube/scheme';

function turns(text: string): Turn[] {
  const p = parseNotation(text);
  if (!p.ok) throw new Error(`${text}: ${p.mistake.message}`);
  return p.turns;
}
const after = (text: string) => applyTurns(SOLVED, turns(text));
const order = (text: string) => {
  let cube = SOLVED;
  for (let n = 1; ; n++) {
    cube = applyTurns(cube, turns(text));
    if (cube === SOLVED) return n;
  }
};
const swap = (cube: string, a: number, b: number) => {
  const s = [...cube];
  [s[a], s[b]] = [s[b]!, s[a]!];
  return s.join('');
};

describe('turns', () => {
  it('tell which turn lies between two cubes', () => {
    const from = after("R U2 F' L D B");
    for (const text of ['R', "U'", 'B2', "R L2", "D' U'"]) {
      const to = applyTurns(from, turns(text));
      expect(applyTurns(from, between(from, to)!)).toBe(to);
    }
    expect(between(from, applyTurns(from, turns('R U')))).toBeNull();
  });
  it('match the Rust cube', () => {
    expect(order("R U R' U'")).toBe(6);
    expect(order('R U')).toBe(105);
    expect(order("R U2 D' B D'")).toBe(1260);
    const u = after('U');
    expect(u[36]).toBe('F');
    expect(u[20]).toBe('R');
  });
  it('are undone by their inverse', () => {
    for (const face of FACES) {
      for (const quarters of [1, 2, 3] as const) {
        expect(applyTurns(SOLVED, [{ face, quarters }, inverse({ face, quarters })])).toBe(SOLVED);
      }
    }
  });
});

describe('notation', () => {
  it('reads the usual forms', () => {
    expect(writeTurns(turns("R U2 F' L2' D3 Ri B’"))).toBe("R U2 F' L2 D' R' B'");
    expect(writeTurns(turns("RUR'U'"))).toBe("R U R' U'");
    expect(writeTurns(turns("(R U R' U')3"))).toBe("R U R' U' R U R' U' R U R' U'");
    expect(writeTurns(turns("((R)2 U)2"))).toBe('R R U R R U');
    expect(turns('')).toEqual([]);
  });
  it('turns slices, wide turns and rotations into face turns', () => {
    // The checkerboard looks the same whichever way it is held.
    expect(after('M2 E2 S2')).toBe(after('U2 D2 F2 B2 L2 R2'));
    expect(writeTurns(turns('x U'))).toBe('F');
    expect(writeTurns(turns('y F'))).toBe('R');
    expect(writeTurns(turns('z R'))).toBe('U');
    expect(writeTurns(turns('Rw U'))).toBe('L F');
    expect(writeTurns(turns('r U'))).toBe('L F');
    // Each of these is a whole rotation written another way.
    for (const [text, same] of [["R M' L'", 'x'], ["U E' D'", 'y'], ["F S B'", 'z'], ["Rw L'", 'x'], ["Lw R'", "x'"]] as const) {
      const [a, b] = [parseNotation(text), parseNotation(same)];
      if (!a.ok || !b.ok) throw new Error(text);
      expect(applyTurns(SOLVED, a.turns), text).toBe(SOLVED);
      expect(a.hold, text).toEqual(b.hold);
    }
  });
  it('says how to hold the cube only when it ends up rotated', () => {
    expect(parseNotation("x R x'")).toMatchObject({ ok: true, hold: null });
    expect(parseNotation('x')).toMatchObject({ ok: true, hold: { up: 'F', front: 'D' } });
  });
  it('points at the exact mistake', () => {
    const mistake = (text: string) => {
      const p = parseNotation(text);
      return p.ok ? null : [p.mistake.at, p.mistake.length];
    };
    expect(mistake("R U Q F")).toEqual([4, 1]);
    expect(mistake("R U4 F")).toEqual([2, 2]);
    expect(mistake("R (U F")).toEqual([2, 1]);
    expect(mistake("R U) F")).toEqual([3, 1]);
    expect(mistake("(R U)0")).toEqual([5, 1]);
    expect(mistake("(R U R' U')9999")).toEqual([11, 4]);
    expect(parseNotation('R m')).toMatchObject({ mistake: { message: expect.stringContaining('Did you mean M?') } });
  });
  it('shows a real prime mark', () => {
    expect(pretty("R'")).toBe('R′');
    expect(pretty('R2')).toBe('R2');
  });
});

describe('possible cubes', () => {
  it('finds every piece, clockwise', () => {
    expect([...CORNERS, ...EDGES].flat().sort((a, b) => a - b)).toEqual(
      Array.from({ length: 54 }, (_, i) => i).filter((i) => i % 9 !== 4),
    );
    expect(CORNERS).toContainEqual([8, 9, 20]);
  });
  it('accepts anything that turns can reach', () => {
    expect(checkCube(SOLVED)).toBeNull();
    expect(checkCube(after("R U2 D' B D' L F2 R' B U L2"))).toBeNull();
  });
  it('gives the reason for the rest', () => {
    const code = (cube: string) => checkCube(cube)?.code;
    const cube = after("R U F' L2 D");
    expect(code(cube.slice(1))).toBe('length');
    expect(code('X' + cube.slice(1))).toBe('letter');
    expect(code('D' + SOLVED.slice(1))).toBe('color_count');
    expect(code(swap(SOLVED, 4, 13))).toBe('centers');
    expect(code(swap(SOLVED, 5, 10))).toBe('flipped_edge');
    const [a, b, c] = CORNERS[0]!;
    expect(code(swap(swap(SOLVED, a!, b!), b!, c!))).toBe('twisted_corner');
    expect(code(swap(SOLVED, a!, b!))).toBe('unknown_piece');
    // The up stickers stay, so these two edges trade places.
    expect(code(swap(SOLVED, 10, 19))).toBe('swapped_pieces');
    expect(code(swap(SOLVED, 10, 28))).toBe('unknown_piece');
  });
});

describe('a cube held another way', () => {
  const scramble = "R U2 F' L D B2 R' U L2";
  it('has every color once, for all 24 ways', () => {
    expect(new Set(WAYS.map((w) => w.up + w.front)).size).toBe(24);
    for (const way of WAYS) expect(Object.values(schemeOf(way)).sort()).toEqual([...FACES].sort());
    expect(schemeOf({ up: 'U', front: 'F' })).toEqual(USUAL);
    expect(schemeOf({ up: 'D', front: 'F' })).toEqual({ U: 'D', F: 'F', R: 'L', D: 'U', B: 'B', L: 'R' });
    // Unknown, or no real way to hold a cube.
    expect(schemeOf(null)).toBe(USUAL);
    expect(schemeOf({ up: 'U', front: 'D' })).toBe(USUAL);
  });
  it('converts there and back', () => {
    const cube = after(scramble);
    for (const way of WAYS) {
      const s = schemeOf(way);
      expect(toMachine(SOLVED, s)).toBe(SOLVED);
      expect(checkCube(toMachine(cube, s))).toBeNull();
      expect(toUsual(toMachine(cube, s), s)).toBe(cube);
    }
    expect(toUsual(cube, USUAL)).toBe(cube);
  });
  it('does the same turns by color as by side', () => {
    // A turn of the machine's right motor is a turn of whichever color sits there.
    for (const way of WAYS) {
      const s = schemeOf(way);
      const sides = turns(scramble);
      const colors = sides.map((t) => ({ ...t, face: s[t.face] }));
      expect(toUsual(applyTurns(SOLVED, sides), s), way.up + way.front).toBe(applyTurns(SOLVED, colors));
    }
  });
});
