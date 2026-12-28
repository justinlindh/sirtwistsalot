import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

const api = process.env.TWIST_API ?? 'http://127.0.0.1:8080';

export default defineConfig({
  plugins: [svelte()],
  build: {
    target: 'es2022',
    // three.js alone is larger than Vite's default limit. It loads after the controls.
    chunkSizeWarningLimit: 700,
  },
  server: {
    proxy: { '/api': { target: api, ws: true } },
  },
  test: {
    include: ['tests/**/*.test.ts'],
  },
});
