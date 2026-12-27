import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// BLUEPRINT frontend. Built into ./dist and served by the Axum backend at "/".
// The dev server proxies /api to the local Blueprint backend (127.0.0.1:8787).
export default defineConfig({
  plugins: [react()],
  base: '/',
  server: {
    port: 5173,
    proxy: {
      '/api': {
        target: 'http://127.0.0.1:8787',
        changeOrigin: false,
      },
    },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    target: 'es2020',
    sourcemap: false,
    assetsInlineLimit: 4096,
  },
});
