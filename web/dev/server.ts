// Serves the routes in section 8.3 of the spec from the stand-in machine.
import { createReadStream } from 'node:fs';
import { stat } from 'node:fs/promises';
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { extname, join, normalize } from 'node:path';
import { type WebSocket, WebSocketServer } from 'ws';
import type { Action } from '../src/lib/api/Action';
import type { CalibrationStep } from '../src/lib/api/CalibrationStep';
import type { CameraId } from '../src/lib/api/CameraId';
import type { Receiver } from '../src/lib/api/Receiver';
import type { Statistics } from '../src/lib/api/Statistics';
import { Machine, PATTERNS, Refusal, SCENARIOS, type Options } from './machine.ts';
import { schemeOf, toMachine } from '../src/lib/cube/scheme.ts';
import { practice } from './practice.ts';
import { draw } from './picture.ts';
import { Famous } from './famous.ts';
import { Duels } from './duel.ts';
import { Races } from './race.ts';
import { Times } from './times.ts';

const TYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.wasm': 'application/wasm',
  '.webmanifest': 'application/manifest+json',
  '.woff2': 'font/woff2',
};

export interface StandIn {
  url: string;
  machine: Machine;
  times: Times;
  famous: Famous;
  /** How often each `POST` path was called, for tests. */
  posts: Map<string, number>;
  /** What listens for real mats and smart cubes. */
  receivers: Receiver[];
  /** Video streams that are open now. */
  streams(): number;
  /** The wire of the mock touchscreen: whether it's plugged in, what it said, and a way to answer. */
  screen: { plugged(): boolean; said: number[]; send(bytes: number[]): void };
  /** Cuts every connection and refuses new ones, as if the machine lost power. */
  setDown(down: boolean): void;
  close(): Promise<void>;
}

export async function serve(options: Options & { port?: number; pages?: string } = {}): Promise<StandIn> {
  const machine = new Machine(options);
  const listeners = new Set<(what: 'times_changed' | 'famous_changed' | 'practice_changed') => void>();
  const times = new Times(() => listeners.forEach((f) => f('times_changed')), options.times ?? 41);
  const famous = new Famous(() => listeners.forEach((f) => f('famous_changed')), options.famous ?? 30);
  const races = new Races(machine, times);
  const duels = new Duels(machine, times);
  const posts = new Map<string, number>();
  const receivers: Receiver[] = [];
  let streams = 0;
  // The far end of the touchscreen's wire. It only carries bytes and knows none of its messages.
  let wire: WebSocket | null = null;
  const said: number[] = [];
  let down = false;
  const http = createServer((req, res) => {
    if (down) {
      req.socket.destroy();
      return;
    }
    answer(req, res).catch((e: unknown) => {
      if (e instanceof Refusal) return json(res, e.problem, e.status);
      console.error(e);
      if (!res.headersSent) json(res, { code: 'internal', message: 'The stand-in broke.', fix: 'Look at its terminal.' }, 500);
    });
  });
  const sockets = new WebSocketServer({ noServer: true });
  http.on('upgrade', (req, socket, head) => {
    if (!down && req.url === '/api/mock/screen') {
      sockets.handleUpgrade(req, socket, head, (ws) => {
        wire?.close(4000);
        wire = ws;
        ws.on('message', (bytes) => said.push(...(bytes as Buffer)));
        ws.on('close', () => {
          if (wire === ws) wire = null;
        });
      });
      return;
    }
    if (down || req.url !== '/api/ws') {
      socket.destroy();
      return;
    }
    sockets.handleUpgrade(req, socket, head, (ws) => {
      ws.send(JSON.stringify({ event: 'state', data: machine.state() }));
      const quiet = machine.listen((event) => ws.send(JSON.stringify(event)));
      const tell = (event: string) => ws.send(JSON.stringify({ event }));
      listeners.add(tell);
      const leave = () => {
        quiet();
        listeners.delete(tell);
      };
      ws.on('close', leave);
      ws.on('error', leave);
    });
  });

  async function answer(req: IncomingMessage, res: ServerResponse): Promise<void> {
    const url = new URL(req.url ?? '/', 'http://stand-in');
    const path = url.pathname;
    const method = req.method ?? 'GET';
    if (method === 'POST') posts.set(path, (posts.get(path) ?? 0) + 1);
    if (!path.startsWith('/api/')) return page(res, path);
    const at = (pattern: RegExp, verb = 'GET') => (method === verb ? pattern.exec(path) : null);
    const is = (verb: string, exact: string) => method === verb && path === exact;
    let m: RegExpExecArray | null;

    if (is('GET', '/api/state')) return json(res, machine.state());
    if (is('POST', '/api/actions')) return done(res, () => machine.start(body), await read(req));
    if (is('POST', '/api/actions/preview')) return json(res, machine.preview(JSON.parse(await read(req))));
    if (is('POST', '/api/stop')) return done(res, () => machine.stop());
    if (is('POST', '/api/read')) return done(res, () => machine.read());
    if (is('PUT', '/api/reading/stickers')) return done(res, () => machine.correct(body), await read(req));
    if ((m = at(/^\/api\/famous\/([^/]+)\/(play|beat)$/, method))) {
      const solve = famous.one(decodeURIComponent(m[1]!));
      if (!solve) throw new Refusal(404, 'not_found', 'There is no such solve.', 'Reload the page.');
      const { summary, scramble, turns_by } = solve;
      const action = (how: string): Action => {
        const own = how === 'own';
        return {
          kind: 'repeat', name: summary.player, scramble: scramble!, turns: own ? null : solve.turns.map((t) => t.name).join(' '),
          turns_by: own ? null : turns_by, total_ms: own ? null : summary.ms, done_ms: null, pace: how === 'slow' ? 'quarter' : 'real',
        };
      };
      if (m[2] === 'beat') return done(res, () => races.beat({ name: summary.player, scramble: scramble!, ms: summary.ms }));
      if (method === 'POST') return done(res, () => machine.start(action(body.how)), await read(req));
      const time = (how: string) => {
        const { total_ms, limited } = machine.preview(action(how)).timing!;
        return { ms: total_ms, limited };
      };
      return json(res, { watch: time('watch'), slow: time('slow') });
    }
    if ((m = at(/^\/api\/times\/(\d+)\/watch$/, 'POST'))) {
      const time = times.one(Number(m[1]));
      if (!time?.scramble) throw new Refusal(404, 'not_found', 'There is no such time any more.', 'Reload the page.');
      const { scramble, turns } = time;
      return done(res, () => machine.start({
        kind: 'repeat', name: 'Your solve', scramble, turns: turns.map((t) => t.turn).join(' '), turns_by: null,
        total_ms: turns.at(-1)!.ms, done_ms: turns.map((t) => t.ms), pace: body.pace,
      }), await read(req));
    }
    if (is('POST', '/api/puppet')) return done(res, () => machine.puppet());
    if (is('POST', '/api/duel')) return done(res, () => duels.start(body), await read(req));
    if (is('DELETE', '/api/duel')) return done(res, () => duels.leave());
    if (is('POST', '/api/duel/swapped')) return done(res, () => duels.swapped());
    if (is('POST', '/api/duel/clock')) return done(res, () => duels.clock(body), await read(req));
    if (is('POST', '/api/race')) return done(res, () => races.start(body), await read(req));
    if (is('POST', '/api/race/swapped')) return done(res, () => races.swapped());
    if (is('POST', '/api/race/skip')) return done(res, () => races.skip());
    if (is('POST', '/api/race/clock')) return done(res, () => races.clock(body), await read(req));
    if (is('GET', '/api/patterns')) return json(res, PATTERNS);
    if (is('GET', '/api/practice')) return json(res, practice(machine.choice));
    if (is('PUT', '/api/practice/choice')) {
      machine.choice = JSON.parse(await read(req));
      listeners.forEach((f) => f('practice_changed'));
      return json(res, machine.choice);
    }
    const smart = req.method === 'POST' && /^\/api\/smart-cubes\/([^/]+)\/(\w+)$/.exec(path);
    if (smart) return done(res, () => machine.smartOrder(decodeURIComponent(smart[1]!), smart[2]!));
    if (is('POST', '/api/lights')) return done(res, () => machine.lights(body.seconds), await read(req));

    if ((m = at(/^\/api\/cameras\/(top|lower)\/stream$/))) return stream(res, m[1] as CameraId);
    if ((m = at(/^\/api\/cameras\/(top|lower)\/last\/(short|long|merged)$/))) {
      const id = m[1] as CameraId;
      const photo = machine.lastPhoto;
      if (photo === null) throw new Refusal(404, 'no_reading', 'Nothing has been read yet.', 'Press Read now first.');
      return picture(res, draw(id, photo.cube, exposure(m[2]!), schemeOf(photo.held)));
    }
    if ((m = at(/^\/api\/runs\/(\d+)\/pictures\/(top|lower)-(short|long)\.jpg$/))) {
      const run = machine.runs.find((r) => r.summary.id === Number(m![1]));
      const scheme = schemeOf(run?.orientation);
      return picture(res, draw(m[2] as CameraId, run?.start ? toMachine(run.start, scheme) : null, exposure(m[3]!), scheme));
    }

    if (is('GET', '/api/settings')) return json(res, machine.getSettings());
    if (is('PUT', '/api/settings')) return json(res, machine.saveSettings(JSON.parse(await read(req))));
    if (is('GET', '/api/settings/schema')) return json(res, machine.getSchema());
    if (is('GET', '/api/settings/versions')) return json(res, machine.versions.map(({ settings: _, ...v }) => v));
    if ((m = at(/^\/api\/settings\/versions\/(\d+)\/restore$/, 'POST'))) return json(res, machine.restoreSettings(Number(m[1])));

    if ((m = at(/^\/api\/calibration\/(\w+)\/start$/, 'POST'))) return done(res, () => machine.startCalibration(m![1] as CalibrationStep));
    if ((m = at(/^\/api\/calibration\/(\w+)\/input$/, 'POST'))) {
      return done(res, () => machine.answerCalibration(m![1] as CalibrationStep, body), await read(req));
    }

    if (is('GET', '/api/runs')) {
      const before = Number(url.searchParams.get('before') ?? Infinity);
      const outcome = url.searchParams.get('outcome');
      const limit = Number(url.searchParams.get('limit') ?? 50);
      const all = machine.runs.map((r) => r.summary).filter((r) => r.id < before && (outcome === null || r.outcome === outcome));
      const runs = all.slice(0, limit);
      return json(res, { runs, next: all.length > limit ? runs.at(-1)!.id : null });
    }
    if (is('GET', '/api/runs/statistics')) return json(res, statistics());
    if ((m = at(/^\/api\/runs\/(\d+)$/))) {
      const run = machine.runs.find((r) => r.summary.id === Number(m![1]));
      if (!run) throw new Refusal(404, 'no_run', "That run isn't kept any more.");
      return json(res, run);
    }

    const limit = Number(url.searchParams.get('limit') ?? 50);
    const found = (there: boolean) => {
      if (!there) throw new Refusal(404, 'not_found', 'There is no such thing.', 'Reload the page.');
      res.writeHead(204).end();
    };
    if (is('GET', '/api/times')) return json(res, times.overview(limit));
    if (is('POST', '/api/times')) {
      const { ms, scramble } = JSON.parse(await read(req));
      return json(res, times.one(times.add({ ms, scramble, source: 'typed' })));
    }
    if (is('GET', '/api/times/practice')) return json(res, times.ofCase(url.searchParams.get('case') ?? '', limit));
    if ((m = at(/^\/api\/times\/(\d+)$/))) {
      const time = times.one(Number(m[1]));
      return time ? json(res, time) : found(false);
    }
    if ((m = at(/^\/api\/times\/(\d+)$/, 'DELETE'))) return found(times.keep(Number(m[1]), false));
    if ((m = at(/^\/api\/times\/(\d+)\/restore$/, 'POST'))) return found(times.keep(Number(m[1]), true));
    if (is('POST', '/api/sessions')) return json(res, times.newSession());
    if ((m = at(/^\/api\/sessions\/(\d+)\/choose$/, 'POST'))) return found(times.choose(Number(m[1])));
    if ((m = at(/^\/api\/sessions\/(\d+)$/, 'DELETE'))) return found(times.keepSession(Number(m[1]), false));
    if ((m = at(/^\/api\/sessions\/(\d+)\/restore$/, 'POST'))) return found(times.keepSession(Number(m[1]), true));
    if ((m = at(/^\/api\/sessions\/(\d+)$/, 'PUT'))) return found(times.rename(Number(m[1]), JSON.parse(await read(req)).name));

    if (is('GET', '/api/famous')) return json(res, famous.library());
    if (is('POST', '/api/famous')) return json(res, famous.add(JSON.parse(await read(req))));
    if (is('POST', '/api/famous/check')) return json(res, famous.check(JSON.parse(await read(req))));
    if (is('POST', '/api/mock/famous')) return done(res, () => famous.more());
    if ((m = at(/^\/api\/famous\/([\w-]+)$/))) {
      const solve = famous.one(m[1]!);
      return solve ? json(res, solve) : found(false);
    }
    if ((m = at(/^\/api\/famous\/([\w-]+)$/, 'DELETE'))) return found(famous.keep(m[1]!, false));
    if ((m = at(/^\/api\/famous\/([\w-]+)\/restore$/, 'POST'))) return found(famous.keep(m[1]!, true));

    if (is('GET', '/api/system')) {
      return json(res, {
        version: '0.1.0',
        firmware: machine.has('link_frozen') ? null : '0.1.0',
        firmware_matches: true,
        uptime_s: Math.round((Date.now() - machine.startedAt) / 1000) + 93_600,
        temperature_c: 51.2,
        power_warning: false,
        power_safe: true,
        free_bytes: 48_300_000_000,
        link_errors: 2,
        camera_restarts: 0,
        screen: wire ? { version: 'web', matches: true, updating: null } : null,
        receivers,
      });
    }
    if (at(/^\/api\/system\/(restart|reboot|shutdown|flash)$/, 'POST')) return done(res, () => {});
    if (is('GET', '/api/system/log')) return json(res, machine.log);
    if (is('GET', '/api/system/report')) return file(res, 'sirtwist-report.json', { log: machine.log, state: machine.state() });
    if (is('GET', '/api/system/backup')) return file(res, 'sirtwist-backup.json', machine.getSettings());
    if (is('POST', '/api/system/backup')) return done(res, () => {}, JSON.stringify((await read(req)).length));

    if (is('GET', '/api/wifi')) return json(res, machine.wifi.state);
    if (is('POST', '/api/wifi/join')) return done(res, () => machine.wifi.join(body), await read(req));
    if (is('POST', '/api/wifi/own')) return done(res, () => machine.wifi.useOwn());
    if (is('POST', '/api/wifi/forget')) return done(res, () => machine.wifi.forget(body.name), await read(req));

    if (is('GET', '/api/mock/scenarios')) return json(res, SCENARIOS);
    if (is('POST', '/api/mock/actions')) return done(res, () => machine.mock(body), await read(req));
    throw new Refusal(404, 'no_route', "The machine doesn't know that request.");
  }

  /** The parsed body of the request being answered. Only read inside `done`. */
  let body: any;
  function done(res: ServerResponse, act: () => void, text = 'null'): void {
    body = JSON.parse(text);
    act();
    res.writeHead(204).end();
  }

  const exposure = (which: string) => ({ exposure: which === 'short' ? 0.45 : which === 'long' ? 1.7 : 1, noise: which === 'short' ? 22 : 10 });

  function stream(res: ServerResponse, id: CameraId): void {
    if (!machine.cameraUp(id)) throw new Refusal(503, 'camera_down', `The ${id} camera isn't answering.`, 'Check its cable.');
    res.writeHead(200, { 'content-type': 'multipart/x-mixed-replace; boundary=frame', 'cache-control': 'no-store' });
    const frame = () => {
      if (!machine.cameraUp(id) || down) {
        res.destroy();
        return;
      }
      // With the lights off, next to nothing can be seen.
      const bright = !machine.lightsOn ? 0.05 : machine.has('dim_lights') ? 0.25 : 1;
      const jpg = draw(id, machine.trueCube, { exposure: bright, noise: 14 }, machine.trueScheme);
      res.write(`--frame\r\ncontent-type: image/jpeg\r\ncontent-length: ${jpg.length}\r\n\r\n`);
      res.write(jpg);
      res.write('\r\n');
    };
    frame();
    // The browser shows a picture only once the next one begins.
    frame();
    const timer = setInterval(frame, 250);
    streams++;
    res.once('close', () => {
      clearInterval(timer);
      streams--;
    });
  }

  function statistics(): Statistics {
    const solves = machine.runs.map((r) => r.summary).filter((r) => r.action.kind === 'solve');
    const times = solves.flatMap((r) => (r.outcome === 'done' && r.times.total_ms !== null ? [r.times.total_ms] : []));
    const mean = (v: number[]) => Math.round(v.reduce((a, b) => a + b, 0) / v.length);
    const trimmed = (n: number) => (times.length < n ? null : mean(times.slice(0, n).sort((a, b) => a - b).slice(1, -1)));
    return {
      solves: solves.length,
      success_rate: solves.length > 0 ? times.length / solves.length : null,
      best_ms: times.length > 0 ? Math.min(...times) : null,
      mean_ms: times.length > 0 ? mean(times) : null,
      average_of_5_ms: trimmed(5),
      average_of_12_ms: trimmed(12),
    };
  }

  async function page(res: ServerResponse, path: string): Promise<void> {
    const root = options.pages;
    if (!root) return json(res, { code: 'no_page', message: 'Open the address that Vite shows instead.', fix: null }, 404);
    const file = join(root, normalize(path === '/' ? '/index.html' : path));
    if (!file.startsWith(root) || !(await stat(file).catch(() => null))?.isFile()) {
      res.writeHead(404).end();
      return;
    }
    res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' });
    createReadStream(file).pipe(res);
  }

  await new Promise<void>((resolve, reject) => {
    http.once('error', reject);
    http.listen(options.port ?? 0, '127.0.0.1', resolve);
  });
  const cut = () => {
    for (const ws of sockets.clients) ws.terminate();
    http.closeAllConnections();
  };
  return {
    url: `http://127.0.0.1:${(http.address() as AddressInfo).port}`,
    machine,
    times,
    famous,
    posts,
    receivers,
    streams: () => streams,
    screen: { plugged: () => wire !== null, said, send: (bytes) => wire?.send(Uint8Array.from(bytes)) },
    setDown(now) {
      down = now;
      if (down) cut();
    },
    close: () => {
      machine.close();
      cut();
      return new Promise((resolve) => http.close(() => resolve()));
    },
  };
}

function json(res: ServerResponse, value: unknown, status = 200): void {
  res.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(value));
}

function file(res: ServerResponse, name: string, value: unknown): void {
  res.writeHead(200, { 'content-type': 'application/json', 'content-disposition': `attachment; filename="${name}"` });
  res.end(JSON.stringify(value, null, 2));
}

function picture(res: ServerResponse, jpg: Buffer): void {
  res.writeHead(200, { 'content-type': 'image/jpeg', 'cache-control': 'no-store' }).end(jpg);
}

async function read(req: IncomingMessage): Promise<string> {
  const parts: Buffer[] = [];
  for await (const part of req) parts.push(part as Buffer);
  return Buffer.concat(parts).toString();
}
