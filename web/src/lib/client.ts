// Requests to the machine. State never comes from here: it arrives over the WebSocket.
import type { Action } from './api/Action';
import type { CalibrationInput } from './api/CalibrationInput';
import type { CalibrationStep } from './api/CalibrationStep';
import type { CameraId } from './api/CameraId';
import type { DuelClock } from './api/DuelClock';
import type { DuelStart } from './api/DuelStart';
import type { FamousSolve } from './api/FamousSolve';
import type { Library } from './api/Library';
import type { LogLine } from './api/LogLine';
import type { MockAction } from './api/MockAction';
import type { MockScenario } from './api/MockScenario';
import type { Outcome } from './api/Outcome';
import type { PageClock } from './api/PageClock';
import type { Pattern } from './api/Pattern';
import type { Plan } from './api/Plan';
import type { Practice } from './api/Practice';
import type { PracticeChoice } from './api/PracticeChoice';
import type { PlayHow } from './api/PlayHow';
import type { PlayTimes } from './api/PlayTimes';
import type { Problem } from './api/Problem';
import type { RaceStart } from './api/RaceStart';
import type { RepeatPace } from './api/RepeatPace';
import type { RunDetail } from './api/RunDetail';
import type { RunPage } from './api/RunPage';
import type { SettingDef } from './api/SettingDef';
import type { Settings } from './api/Settings';
import type { SettingsVersion } from './api/SettingsVersion';
import type { SolveCheck } from './api/SolveCheck';
import type { State } from './api/State';
import type { Statistics } from './api/Statistics';
import type { StickerCorrection } from './api/StickerCorrection';
import type { SystemInfo } from './api/SystemInfo';
import type { Time } from './api/Time';
import type { TimesOverview } from './api/TimesOverview';
import type { TimeSummary } from './api/TimeSummary';
import type { Wifi } from './api/Wifi';
import type { WifiJoin } from './api/WifiJoin';

/** A solve as somebody types it in. */
export interface TypedSolve {
  player: string;
  /** `null` while there is no time yet. */
  ms: number | null;
  scramble: string;
  turns: string;
  turns_by: string;
}

export class RequestError extends Error {
  readonly problem: Problem;
  /** Characters before the mistake, if the text of a scramble couldn't be read. */
  readonly at: number | null;
  constructor(problem: Problem, at: number | null = null) {
    super(problem.message);
    this.problem = problem;
    this.at = at;
  }
}

export function problemOf(error: unknown): Problem {
  if (error instanceof RequestError) return error.problem;
  return { code: 'unexpected', message: 'Something went wrong on this page.', fix: 'Reload it and try again.' };
}

function isProblem(body: unknown): body is Problem & { at?: unknown } {
  return typeof body === 'object' && body !== null && 'message' in body && typeof body.message === 'string';
}

async function request(method: string, path: string, body?: BodyInit | null, timeout = 8000, type?: string): Promise<Response> {
  let answer: Response;
  try {
    answer = await fetch(path, {
      method,
      body: body ?? null,
      headers: type ? { 'content-type': type } : {},
      cache: 'no-store',
      signal: AbortSignal.timeout(timeout),
    });
  } catch {
    throw new RequestError({
      code: 'no_answer',
      message: "The machine didn't answer.",
      fix: method === 'GET' ? 'Check that it is on.' : 'It may still have heard you. Look at the machine before trying again.',
    });
  }
  if (answer.ok) return answer;
  const said: unknown = await answer.json().catch(() => null);
  if (isProblem(said)) {
    throw new RequestError(
      { code: said.code, message: said.message, fix: said.fix ?? null },
      typeof said.at === 'number' ? said.at : null,
    );
  }
  throw new RequestError({
    code: 'unexpected',
    message: "The machine couldn't do that.",
    fix: 'The log on the System page may say why.',
  });
}

const get = async <T>(path: string, timeout?: number): Promise<T> =>
  (await request('GET', path, null, timeout)).json() as Promise<T>;

const send = (method: string, path: string, body?: unknown, timeout?: number) =>
  request(method, path, body === undefined ? null : JSON.stringify(body), timeout, body === undefined ? undefined : 'application/json');

const post = async (path: string, body?: unknown, timeout?: number): Promise<void> => {
  await send('POST', path, body, timeout);
};

export const client = {
  state: (timeout?: number) => get<State>('/api/state', timeout),
  start: (action: Action) => post('/api/actions', action),
  preview: async (action: Action) => (await send('POST', '/api/actions/preview', action)).json() as Promise<Plan>,
  stop: () => post('/api/stop'),
  read: () => post('/api/read'),
  correct: async (stickers: StickerCorrection[]) => {
    await send('PUT', '/api/reading/stickers', stickers);
  },
  patterns: () => get<Pattern[]>('/api/patterns'),
  practice: () => get<Practice>('/api/practice'),
  choosePractice: async (choice: PracticeChoice) => (await send('PUT', '/api/practice/choice', choice)).json() as Promise<PracticeChoice>,
  lights: (seconds: number) => post('/api/lights', { seconds }),

  smartCube: (id: string, order: 'take' | 'forget' | 'solved') => post(`/api/smart-cubes/${id}/${order}`),

  schema: () => get<SettingDef[]>('/api/settings/schema'),
  saveSettings: async (settings: Settings) => (await send('PUT', '/api/settings', settings)).json() as Promise<Settings>,
  settingsVersions: () => get<SettingsVersion[]>('/api/settings/versions'),
  restoreSettings: (version: number) => post(`/api/settings/versions/${version}/restore`),

  startCalibration: (step: CalibrationStep) => post(`/api/calibration/${step}/start`),
  answerCalibration: (step: CalibrationStep, input: CalibrationInput) => post(`/api/calibration/${step}/input`, input),

  runs: (query: { before?: number | null; outcome?: Outcome | null; limit?: number }) => {
    const q = new URLSearchParams();
    for (const [k, v] of Object.entries(query)) if (v !== null && v !== undefined) q.set(k, String(v));
    return get<RunPage>(`/api/runs?${q}`);
  },
  run: (id: number) => get<RunDetail>(`/api/runs/${id}`),
  statistics: () => get<Statistics>('/api/runs/statistics'),

  times: (limit: number) => get<TimesOverview>(`/api/times?limit=${limit}`),
  typeTime: async (ms: number, scramble: string | null) => {
    await send('POST', '/api/times', { ms, scramble });
  },
  timesOfCase: (name: string, limit: number) => get<TimeSummary[]>(`/api/times/practice?${new URLSearchParams({ case: name, limit: String(limit) })}`),
  time: (id: number) => get<Time>(`/api/times/${id}`),
  deleteTime: async (id: number) => {
    await send('DELETE', `/api/times/${id}`);
  },
  restoreTime: (id: number) => post(`/api/times/${id}/restore`),
  newSession: () => post('/api/sessions'),
  chooseSession: (id: number) => post(`/api/sessions/${id}/choose`),
  deleteSession: async (id: number) => {
    await send('DELETE', `/api/sessions/${id}`);
  },
  restoreSession: (id: number) => post(`/api/sessions/${id}/restore`),
  renameSession: async (id: number, name: string) => {
    await send('PUT', `/api/sessions/${id}`, { name });
  },

  /** How long the machine would take to show it, with the tips and the speed of now. */
  playTimes: (id: string) => get<PlayTimes>(`/api/famous/${encodeURIComponent(id)}/play`),
  playSolve: (id: string, how: PlayHow) => post(`/api/famous/${encodeURIComponent(id)}/play`, { how }),
  beatSolve: (id: string) => post(`/api/famous/${encodeURIComponent(id)}/beat`),

  /** The machine repeats a solve that was done with a smart cube. */
  watchTime: (id: number, pace: RepeatPace) => post(`/api/times/${id}/watch`, { pace }),
  /** The machine does what the smart cube in the hand does. */
  puppet: () => post('/api/puppet'),
  duel: (start: DuelStart) => post('/api/duel', start),
  duelSwapped: () => post('/api/duel/swapped'),
  duelClock: (clock: DuelClock) => post('/api/duel/clock', clock),
  leaveDuel: async () => {
    await send('DELETE', '/api/duel');
  },
  race: (start: RaceStart) => post('/api/race', start),
  raceSwapped: () => post('/api/race/swapped'),
  raceSkip: () => post('/api/race/skip'),
  raceClock: (clock: PageClock) => post('/api/race/clock', clock),
  famous: () => get<Library>('/api/famous'),
  famousSolve: (id: string) => get<FamousSolve>(`/api/famous/${encodeURIComponent(id)}`),
  checkSolve: async (solve: TypedSolve) => (await send('POST', '/api/famous/check', solve)).json() as Promise<SolveCheck>,
  /** Returns its id. */
  addSolve: async (solve: TypedSolve) => (await send('POST', '/api/famous', solve)).json() as Promise<string>,
  deleteSolve: async (id: string) => {
    await send('DELETE', `/api/famous/${encodeURIComponent(id)}`);
  },
  restoreSolve: (id: string) => post(`/api/famous/${encodeURIComponent(id)}/restore`),

  system: () => get<SystemInfo>('/api/system'),
  /** Flashing answers once it's done, and the others wait for one that goes on. */
  systemDo: (what: 'restart' | 'reboot' | 'shutdown' | 'flash') => post(`/api/system/${what}`, undefined, 90_000),
  log: () => get<LogLine[]>('/api/system/log'),
  restoreBackup: async (file: Blob) => {
    await request('POST', '/api/system/backup', file, 60_000, 'application/octet-stream');
  },

  wifi: () => get<Wifi>('/api/wifi', 3000),
  joinWifi: (wish: WifiJoin) => post('/api/wifi/join', wish),
  useOwnWifi: () => post('/api/wifi/own'),
  forgetWifi: (name: string) => post('/api/wifi/forget', { name }),

  scenarios: () => get<MockScenario[]>('/api/mock/scenarios'),
  /** Lets the mock find out that there is a new famous solve. */
  mockFamous: () => post('/api/mock/famous'),
  mock: (action: MockAction) => post('/api/mock/actions', action),
};

export const REPORT_URL = '/api/system/report';
export const BACKUP_URL = '/api/system/backup';
export const streamUrl = (camera: CameraId) => `/api/cameras/${camera}/stream`;
export const lastUrl = (camera: CameraId, which: 'short' | 'long' | 'merged', reading: number) =>
  `/api/cameras/${camera}/last/${which}?t=${reading}`;
