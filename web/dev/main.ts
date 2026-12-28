// Runs the stand-in server: `npm run mock -- --port 8080 --speed 1 --fresh --no-history`.
import { existsSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { serve } from './server.ts';

const { values } = parseArgs({
  options: {
    port: { type: 'string', default: '8080' },
    speed: { type: 'string', default: '1' },
    profile: { type: 'string' },
    fresh: { type: 'boolean', default: false },
    'no-history': { type: 'boolean', default: false },
  },
});
const dist = new URL('../dist', import.meta.url).pathname;
const { url } = await serve({
  port: Number(values.port),
  speed: Number(values.speed),
  fresh: values.fresh,
  ...(values.profile ? { profile: values.profile } : {}),
  ...(values['no-history'] ? { history: 0 } : {}),
  ...(existsSync(dist) ? { pages: dist } : {}),
});
console.log(`Stand-in machine at ${url}${existsSync(dist) ? ', with the page from the last build' : ''}`);
