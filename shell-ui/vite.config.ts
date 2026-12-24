import react from '@vitejs/plugin-react';
import type { Plugin } from 'vite';
import { defineConfig } from 'vitest/config';

// Relative base: the built page is served from the app origin root and from `frontend/`
// on disk alike, so asset URLs must not assume a host path.
// The page carries a strict Content-Security-Policy (no inline scripts; the only network from the
// page itself is Thing Remote's socket to the local link, every other call goes through Rust). The dev server injects an inline script for hot reload,
// which that policy forbids, so the tag is left out there only.
const csp = (): Plugin => ({
  name: 'thingblock-csp',
  apply: 'serve',
  transformIndexHtml: (html) =>
    html.replace(/<meta\s+http-equiv="Content-Security-Policy"[\s\S]*?\/>\s*/, ''),
});

export default defineConfig({
  base: './',
  plugins: [react(), csp()],
  server: { port: 1420, strictPort: true },
  build: { outDir: 'dist', emptyOutDir: true },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    globals: false,
  },
});
