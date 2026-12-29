// A stand-in for the machine's Wi-Fi, with made-up networks. It touches nothing of this computer.
import type { Wifi } from '../src/lib/api/Wifi';
import type { WifiJoin } from '../src/lib/api/WifiJoin';
import type { WifiLock } from '../src/lib/api/WifiLock';
import type { WifiNow } from '../src/lib/api/WifiNow';

export const PASSWORD = 'speedcube';

const HOME: [string, number, WifiLock][] = [
  ['Twist Home', 88, 'password'],
  ["Neighbor's Wi-Fi", 71, 'password'],
  ['Open Sesame', 64, 'open'],
  ['Campus', 41, 'other'],
  ['Vanishing Act', 20, 'password'],
];
const ELSEWHERE: [string, number, WifiLock][] = [
  ['Cube Shop', 82, 'password'],
  ['Competition Hall', 66, 'password'],
  ['Food Court Free Wi-Fi', 45, 'open'],
];

export class StandInWifi {
  state: Wifi = {
    now: { kind: 'joined', name: 'Twist Home', strength: 88 },
    cable: false,
    nearby: [],
    known: ['Twist Home', 'Grandma'],
    failed: null,
    url: 'http://sirtwist.local',
    ip: '192.168.1.23',
    own: { name: 'Sir Twists-a-Lot', password: 'hq7mkx3fwp', code: 'WIFI:T:WPA;S:Sir Twists-a-Lot;P:hq7mkx3fwp;;', chosen: false },
  };
  private readonly later: (ms: number, f: () => void) => void;
  private away = false;

  constructor(later: (ms: number, f: () => void) => void) {
    this.later = later;
    this.carry(false);
  }

  private set(change: Partial<Wifi>): void {
    this.state = { ...this.state, ...change };
  }

  private rest(): WifiNow {
    if (this.state.own.chosen) return { kind: 'own' };
    const near = this.state.known.find((k) => this.state.nearby.some((n) => n.name === k));
    return near ? { kind: 'joined', name: near, strength: this.state.nearby.find((n) => n.name === near)!.strength } : { kind: 'own' };
  }

  carry(away: boolean): void {
    this.away = away;
    this.set({ nearby: (away ? ELSEWHERE : HOME).map(([name, strength, lock]) => ({ name, strength, lock })), now: { kind: 'alone' }, ip: null });
    if (!away) this.set({ now: this.rest(), ip: '192.168.1.23' });
    else this.later(1500, () => this.state.now.kind === 'alone' && this.away && this.set({ now: this.rest(), ip: '10.42.0.1' }));
  }

  join(wish: WifiJoin): void {
    this.set({ now: { kind: 'joining', name: wish.name }, failed: null, ip: null });
    this.later(1500, () => {
      const near = this.state.nearby.find((n) => n.name === wish.name && n.name !== 'Vanishing Act');
      const known = this.state.known.includes(wish.name) && wish.password === null;
      if (near && (near.lock === 'open' || known || wish.password === PASSWORD)) {
        this.set({ known: [wish.name, ...this.state.known.filter((k) => k !== wish.name)], ip: '192.168.7.4', own: { ...this.state.own, chosen: false } });
        this.set({ now: this.rest() });
        return;
      }
      const problem = near
        ? { code: 'wifi_password', message: `The password for "${wish.name}" is wrong.`, fix: 'Type it again.' }
        : { code: 'wifi_out_of_reach', message: `"${wish.name}" is out of reach.`, fix: "Check that it's on, or move the machine closer to it." };
      this.set({ now: this.rest(), failed: { name: wish.name, problem }, ip: '192.168.1.23' });
    });
  }

  useOwn(): void {
    const own = { ...this.state.own, chosen: true };
    if (this.state.now.kind === 'own') return this.set({ own });
    this.set({ now: { kind: 'joining', name: own.name }, failed: null, ip: null });
    this.later(1500, () => this.set({ own, now: { kind: 'own' }, ip: '10.42.0.1' }));
  }

  forget(name: string): void {
    this.set({ known: this.state.known.filter((k) => k !== name) });
  }
}
