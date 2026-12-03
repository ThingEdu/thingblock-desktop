import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

// Relative base: the built page is served from the app origin root and from `frontend/`
// on disk alike, so asset URLs must not assume a host path.
export default defineConfig({
  base: './',
  plugins: [react()],
  server: { port: 1420, strictPort: true },
  build: { outDir: 'dist', emptyOutDir: true },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    globals: false,
  },
});
