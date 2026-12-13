import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

// The page of the window (doc/fsch_impl_ui.md). Relative paths, so the built page is served by the
// window itself. Drawn with react-comp-misc's Material UI kit (given this app's words and store by
// src/kit-host.js), with this app's own copy of each library the kit draws with.
const requireHere = createRequire(import.meta.url);
const { reactCompMiscLocate } = requireHere('../script-build/locate.js');

const here = fileURLToPath(new URL('.', import.meta.url));
const appDir = path.join(here, '..');
const reactCompMisc = reactCompMiscLocate();
const { kitAliasList, kitDedupeList } = requireHere(path.join(reactCompMisc, 'mui', 'vite.cjs'));

export default defineConfig({
  root: here,
  base: './',
  plugins: [react()],
  resolve: {
    alias: [...kitAliasList(reactCompMisc)],
    dedupe: [...kitDedupeList(reactCompMisc), 'react', 'react-dom', '@emotion/react', '@emotion/styled', '@mui/material', '@mui/icons-material', '@mui/system', 'mobx', 'mobx-react-lite'],
  },
  // the window opens this address while the page is developed (src-tauri/tauri.conf.json: devUrl)
  server: { port: 45441, strictPort: true, host: 'localhost', fs: { allow: [appDir, reactCompMisc] } },
  clearScreen: false,
  build: { outDir: 'dist', emptyOutDir: true, chunkSizeWarningLimit: 2000, target: ['es2021', 'chrome105', 'safari15'] },
});
