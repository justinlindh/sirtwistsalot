// Draws the cube with three.js. Draws only when something has changed.
import {
  CanvasTexture,
  DirectionalLight,
  ExtrudeGeometry,
  Group,
  HemisphereLight,
  Mesh,
  Matrix4,
  MeshBasicMaterial,
  MeshStandardMaterial,
  PerspectiveCamera,
  PlaneGeometry,
  Quaternion,
  Scene,
  Shape,
  SRGBColorSpace,
  Vector3,
  WebGLRenderer,
} from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';
import type { Face } from '../api/Face';
import { FACES, NORMALS, PLACES, type Turn, type Vec } from '../cube/cube.ts';
import { COLORS, LETTER_COLORS } from '../cube/colors.ts';
import type { Scheme } from '../cube/scheme.ts';
import { type Rotation, same, towards, UPRIGHT } from './held.ts';
import type { TurnPlayer } from './player.ts';
import { angleOf, type Roll, rolled, rollOf } from './roll.ts';

export interface Look {
  /** The colors of the sides that the cube's letters stand for. */
  scheme: Scheme;
  letters: boolean;
}

interface Piece {
  group: Group;
  cubie: Vec;
}

interface Sticker {
  tile: Mesh<ExtrudeGeometry, MeshStandardMaterial>;
  letter: Mesh<PlaneGeometry, MeshBasicMaterial>;
}

const UNKNOWN = '#6f6a62';
const HOME = { yaw: -0.6, pitch: 0.46 };
const MAX_PITCH = 1.4;
/** How long tipping the whole cube over takes. */
const TIP_MS = 700;
/** Half the angle that the view covers, and the room that a turning layer needs. */
const HALF_ANGLE = (14 * Math.PI) / 180;
const REACH = 2.45;

function tileShape(size: number, radius: number): Shape {
  const h = size / 2;
  const s = new Shape();
  s.moveTo(-h + radius, -h);
  s.lineTo(h - radius, -h);
  s.quadraticCurveTo(h, -h, h, -h + radius);
  s.lineTo(h, h - radius);
  s.quadraticCurveTo(h, h, h - radius, h);
  s.lineTo(-h + radius, h);
  s.quadraticCurveTo(-h, h, -h, h - radius);
  s.lineTo(-h, -h + radius);
  s.quadraticCurveTo(-h, -h, -h + radius, -h);
  return s;
}

function letterTexture(letter: string, color: string): CanvasTexture {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 128;
  const c = canvas.getContext('2d')!;
  c.fillStyle = color;
  c.font = '700 92px "Archivo Variable", sans-serif';
  c.textAlign = 'center';
  c.textBaseline = 'middle';
  c.fillText(letter, 64, 70);
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  texture.anisotropy = 4;
  return texture;
}

export class CubeScene {
  readonly player: TurnPlayer;
  private readonly host: HTMLElement;
  private readonly renderer: WebGLRenderer;
  private readonly scene = new Scene();
  private readonly camera = new PerspectiveCamera((HALF_ANGLE * 360) / Math.PI, 1, 1, 60);
  private readonly cube = new Group();
  private readonly pieces: Piece[] = [];
  private readonly stickers: Sticker[] = [];
  private readonly tiles = new Map<Face | null, MeshStandardMaterial>();
  private readonly letters = new Map<Face, MeshBasicMaterial>();
  private readonly watcher: ResizeObserver;
  private look: Look | null = null;
  private yaw = HOME.yaw;
  private pitch = HOME.pitch;
  /** How a smart cube is turned in the hand, and how it's shown on the way there. */
  private rotation: Rotation = UPRIGHT;
  private shownRotation: Rotation = UPRIGHT;
  private request = 0;
  private frames = 0;
  private size: [number, number] = [0, 0];
  private painted: string | null | undefined;
  /** The way the whole cube is held, and the way it was held before. */
  private readonly held = new Quaternion();
  private readonly heldBefore = new Quaternion();
  private tippedAt = -Infinity;

  constructor(host: HTMLElement, player: TurnPlayer) {
    this.host = host;
    this.player = player;
    this.renderer = new WebGLRenderer({ antialias: true, alpha: true, powerPreference: 'low-power' });
    this.renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    this.renderer.domElement.setAttribute('aria-hidden', 'true');
    this.renderer.domElement.addEventListener('webglcontextrestored', () => this.draw());
    host.append(this.renderer.domElement);

    // The lights stay with the viewer, so every side is equally clear.
    const key = new DirectionalLight('#fffaf2', 1.7);
    key.position.set(-2, 4, 12);
    const fill = new DirectionalLight('#ffffff', 0.9);
    fill.position.set(9, 1, 5);
    this.scene.add(new HemisphereLight('#ffffff', '#cfc9be', 1.75), key, fill, this.cube);

    this.build();
    this.watcher = new ResizeObserver(() => this.resize());
    this.watcher.observe(host);
    this.resize();
  }

  private build(): void {
    const body = new RoundedBoxGeometry(0.985, 0.985, 0.985, 4, 0.11);
    const plastic = new MeshStandardMaterial({ color: '#191817', roughness: 0.5 });
    const tile = new ExtrudeGeometry(tileShape(0.8, 0.15), {
      depth: 0.012, bevelEnabled: true, bevelThickness: 0.012, bevelSize: 0.012, bevelSegments: 2, curveSegments: 6,
    });
    const letter = new PlaneGeometry(0.6, 0.6);
    for (let x = -1; x <= 1; x++) {
      for (let y = -1; y <= 1; y++) {
        for (let z = -1; z <= 1; z++) {
          if (x === 0 && y === 0 && z === 0) continue;
          const group = new Group();
          group.add(new Mesh(body, plastic));
          this.cube.add(group);
          this.pieces.push({ group, cubie: [x, y, z] });
        }
      }
    }
    const hidden = new MeshBasicMaterial({ visible: false });
    for (const p of PLACES) {
      const holder = new Group();
      const normal = new Vector3(...p.normal);
      holder.position.copy(normal).multiplyScalar(0.487);
      // Turned so that letters read upright on the sides, and toward the front on top.
      const up = p.normal[1] === 0 ? new Vector3(0, 1, 0) : new Vector3(0, 0, -p.normal[1]);
      holder.up.copy(up);
      holder.lookAt(holder.position.clone().add(normal));
      const sticker: Sticker = {
        tile: new Mesh(tile, new MeshStandardMaterial()),
        letter: new Mesh(letter, hidden),
      };
      sticker.letter.position.z = 0.03;
      holder.add(sticker.tile, sticker.letter);
      this.pieces.find((q) => q.cubie.every((v, i) => v === p.cubie[i]))!.group.add(holder);
      this.stickers.push(sticker);
    }
  }

  setLook(look: Look): void {
    this.look = look;
    for (const m of [...this.tiles.values(), ...this.letters.values()]) {
      if (m instanceof MeshBasicMaterial) m.map?.dispose();
      m.dispose();
    }
    for (const face of FACES) {
      const color = look.scheme[face];
      this.tiles.set(face, new MeshStandardMaterial({ color: COLORS[color], roughness: 0.42 }));
      this.letters.set(
        face,
        new MeshBasicMaterial({ map: letterTexture(color, LETTER_COLORS[color]), transparent: true, depthWrite: false }),
      );
    }
    this.tiles.set(null, new MeshStandardMaterial({ color: UNKNOWN, roughness: 0.6 }));
    this.painted = undefined;
    this.draw();
  }

  turnView(dx: number, dy: number): void {
    this.yaw += dx;
    this.pitch = Math.min(MAX_PITCH, Math.max(-MAX_PITCH, this.pitch + dy));
    this.draw();
  }

  /** Turns the cube as a hand does. It gets there within a few pictures. */
  setRotation(way: Rotation | null): void {
    this.rotation = way ?? UPRIGHT;
    if (this.player.still) this.shownRotation = this.rotation;
    this.draw();
  }

  /** Looks from the front, or at the three sides that the front view hides. */
  setView(side: 'front' | 'back'): void {
    this.yaw = side === 'front' ? HOME.yaw : HOME.yaw + Math.PI;
    this.pitch = side === 'front' ? HOME.pitch : -HOME.pitch;
    this.draw();
  }

  /** Tips the whole cube over, so that these two sides end up on top and in front. */
  hold(up: Face, front: Face, now: number | null): void {
    const [y, z] = [new Vector3(...NORMALS[up]), new Vector3(...NORMALS[front])];
    const turned = new Matrix4().makeBasis(new Vector3().crossVectors(y, z), y, z).transpose();
    this.heldBefore.copy(this.held);
    this.held.setFromRotationMatrix(turned);
    this.tippedAt = now ?? -Infinity;
    this.draw();
  }

  /** Asks for a new picture. Cheap to call often. */
  draw(): void {
    if (this.request !== 0) return;
    this.host.dataset['drawing'] = 'true';
    this.request = requestAnimationFrame((now) => this.frame(now));
  }

  private frame(now: number): void {
    this.request = 0;
    const shown = this.player.at(now);
    const swinging = !same(this.shownRotation, this.rotation);
    this.shownRotation = swinging ? towards(this.shownRotation, this.rotation, 0.4) : this.rotation;
    this.paint(shown.cube);
    const roll = rollOf(this.player.holds);
    this.pose(shown.turns, shown.progress, roll);
    const tipped = Math.min(1, Math.max(0, (now - this.tippedAt) / TIP_MS));
    this.cube.quaternion
      .setFromAxisAngle(new Vector3(1, 0, 0), this.pitch)
      .multiply(new Quaternion().setFromAxisAngle(new Vector3(0, 1, 0), this.yaw))
      .multiply(this.heldBefore.clone().slerp(this.held, tipped * tipped * (3 - 2 * tipped)))
      .multiply(new Quaternion(...this.shownRotation))
      .multiply(rolled(roll, shown.progress));
    this.renderer.render(this.scene, this.camera);
    this.host.dataset['frames'] = String(++this.frames);
    if (this.player.moving || tipped < 1 || swinging) {
      this.draw();
    } else {
      this.host.dataset['drawing'] = 'false';
      this.host.dataset['cube'] = shown.cube ?? '';
    }
  }

  private paint(cube: string | null): void {
    if (this.painted === cube || !this.look) return;
    this.painted = cube;
    this.stickers.forEach((s, i) => {
      const face = (cube?.[i] ?? null) as Face | null;
      s.tile.material = this.tiles.get(face)!;
      s.letter.visible = this.look!.letters && face !== null;
      if (face !== null) s.letter.material = this.letters.get(face)!;
    });
  }

  private pose(turns: readonly Turn[], progress: number, roll: Roll): void {
    const spin = new Quaternion();
    for (const { group, cubie } of this.pieces) {
      group.position.set(...cubie);
      group.quaternion.identity();
      for (const t of turns) {
        const axis = NORMALS[t.face];
        if (axis[0] * cubie[0] + axis[1] * cubie[1] + axis[2] * cubie[2] !== 1) continue;
        spin.setFromAxisAngle(new Vector3(...axis), angleOf(t, roll) * progress);
        group.position.applyQuaternion(spin);
        group.quaternion.copy(spin);
      }
    }
  }

  private resize(): void {
    const { clientWidth: w, clientHeight: h } = this.host;
    // Setting a size, even the same one, throws the picture away.
    if (w === 0 || h === 0 || (w === this.size[0] && h === this.size[1])) return;
    this.size = [w, h];
    this.renderer.setSize(w, h);
    this.camera.aspect = w / h;
    const narrow = Math.min(HALF_ANGLE, Math.atan(Math.tan(HALF_ANGLE) * this.camera.aspect));
    this.camera.position.z = REACH / Math.sin(narrow);
    this.camera.updateProjectionMatrix();
    this.draw();
  }

  dispose(): void {
    cancelAnimationFrame(this.request);
    this.watcher.disconnect();
    this.scene.traverse((o) => {
      if (o instanceof Mesh) o.geometry.dispose();
    });
    this.renderer.dispose();
    this.renderer.forceContextLoss();
    this.renderer.domElement.remove();
  }
}
