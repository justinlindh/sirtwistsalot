// Draws what the two cameras would see, and says where each sticker is in the picture.
import jpeg from 'jpeg-js';
import type { CameraId } from '../src/lib/api/CameraId';
import type { Face } from '../src/lib/api/Face';
import { COLORS } from '../src/lib/cube/colors.ts';
import { type Scheme, USUAL } from '../src/lib/cube/scheme.ts';
import { AXES, faceOf, NORMALS, PLACES, type Vec } from '../src/lib/cube/cube.ts';

export const WIDTH = 768;
export const HEIGHT = 432;

export type Point = [number, number];
export type Quad = [Point, Point, Point, Point];
type Rgb = readonly [number, number, number];

const SEEN: Record<CameraId, readonly Face[]> = { top: ['U', 'L', 'B'], lower: ['D', 'R', 'F'] };

/** The far corner sticker of each face, behind its own motor tip. */
export const HIDDEN = [8, 11, 18, 33, 44, 51];

export const cameraOf = (face: Face): CameraId => (SEEN.top.includes(face) ? 'top' : 'lower');

const sub = (a: Vec, b: Vec): Vec => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: Vec, b: Vec): Vec => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const unit = (a: Vec): Vec => {
  const n = Math.hypot(...a);
  return [a[0] / n, a[1] / n, a[2] / n];
};
/** A point on a face: `out` from the middle of the cube, then across and down. */
const onFace = (face: Face, across: number, down: number, out = 1.5): Vec => {
  const n = NORMALS[face];
  const [a, d] = AXES[face];
  return [0, 1, 2].map((i) => n[i]! * out + a[i]! * across + d[i]! * down) as unknown as Vec;
};

function camera(id: CameraId) {
  const eye: Vec = id === 'top' ? [-5.2, 5.6, -5.4] : [5.2, -5.6, 5.4];
  const forward = unit(sub([0, 0, 0], eye));
  const right = unit(cross(forward, [0, 1, 0]));
  const up = cross(right, forward);
  return (p: Vec): Point => {
    const v = sub(p, eye);
    const depth = dot(v, forward);
    const zoom = 1.62;
    return [0.5 + ((dot(v, right) / depth) * zoom * HEIGHT) / WIDTH, 0.5 - (dot(v, up) / depth) * zoom];
  };
}

const VIEWS = { top: camera('top'), lower: camera('lower') };

const square = (face: Face, across: number, down: number, half: number): Quad => {
  const view = VIEWS[cameraOf(face)];
  return [
    view(onFace(face, across - half, down - half)),
    view(onFace(face, across + half, down - half)),
    view(onFace(face, across + half, down + half)),
    view(onFace(face, across - half, down + half)),
  ];
};

export const faceCorners = (face: Face): Quad => square(face, 0, 0, 1.5);

export function outline(sticker: number, half = 0.4): Quad {
  const face = faceOf(sticker);
  return square(face, (sticker % 3) - 1, Math.floor((sticker % 9) / 3) - 1, half);
}

const rgb = (hex: string): Rgb => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as unknown as Rgb;
export const STICKER_RGB = Object.fromEntries(Object.entries(COLORS).map(([f, c]) => [f, rgb(c)])) as Record<Face, Rgb>;

const LIGHT: Record<Face, number> = { U: 1, L: 0.82, B: 0.68, F: 0.95, R: 0.8, D: 0.55 };

export interface Look {
  /** Brightness, where 1 is a good exposure. */
  exposure: number;
  noise: number;
}

/** `cube` is relative to the machine, and `scheme` has the colors of its sides. */
export function draw(id: CameraId, cube: string | null, look: Look, scheme: Scheme = USUAL): Buffer {
  const data = Buffer.alloc(WIDTH * HEIGHT * 4);
  const paint = (points: readonly Point[], color: Rgb, light: number) => {
    const px = points.map(([x, y]) => [x * WIDTH, y * HEIGHT] as const);
    const top = Math.max(0, Math.floor(Math.min(...px.map((p) => p[1]))));
    const bottom = Math.min(HEIGHT - 1, Math.ceil(Math.max(...px.map((p) => p[1]))));
    for (let y = top; y <= bottom; y++) {
      const hits: number[] = [];
      px.forEach(([x0, y0], i) => {
        const [x1, y1] = px[(i + 1) % px.length]!;
        if (y0 <= y !== y1 <= y) hits.push(x0 + ((y - y0) / (y1 - y0)) * (x1 - x0));
      });
      if (hits.length < 2) continue;
      const from = Math.max(0, Math.round(Math.min(...hits)));
      const to = Math.min(WIDTH - 1, Math.round(Math.max(...hits)));
      for (let x = from; x <= to; x++) for (let c = 0; c < 3; c++) data[(y * WIDTH + x) * 4 + c] = color[c]! * light;
    }
  };
  const disc = (face: Face, across: number, down: number, r: number): Point[] =>
    Array.from({ length: 28 }, (_, i) => {
      const a = (i / 28) * 2 * Math.PI;
      return VIEWS[id](onFace(face, across + r * Math.cos(a), down + r * Math.sin(a), 1.52));
    });

  paint([[0, 0], [1, 0], [1, 1], [0, 1]], [34, 33, 31], 1);
  // The white frame behind the cube.
  for (const x of id === 'top' ? [0.07, 0.9] : [0.05, 0.92]) paint([[x, 0], [x + 0.035, 0], [x + 0.035, 1], [x, 1]], [196, 193, 186], 0.6);

  for (const face of SEEN[id]) {
    if (cube !== null) {
      paint(faceCorners(face), [22, 22, 22], LIGHT[face]);
      PLACES.forEach((_, i) => {
        if (faceOf(i) !== face) return;
        const color = STICKER_RGB[scheme[cube[i] as Face]];
        paint(outline(i, 0.43), color, LIGHT[face]);
        if (HIDDEN.includes(i)) paint(outline(i, 0.56), [62, 62, 60], 1);
      });
    }
    paint(disc(face, 0, 0, 0.36), [78, 77, 74], 1);
    paint(disc(face, 0, 0, 0.13), [168, 166, 160], 1);
  }
  for (let i = 0; i < data.length; i += 4) {
    const grain = (Math.random() - 0.5) * look.noise;
    for (let c = 0; c < 3; c++) data[i + c] = Math.max(0, Math.min(255, data[i + c]! * look.exposure + grain));
    data[i + 3] = 255;
  }
  return jpeg.encode({ data, width: WIDTH, height: HEIGHT }, 78).data;
}
