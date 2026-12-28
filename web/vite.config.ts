import { fileURLToPath } from 'node:url'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'
import { devHostWorkspace } from '@kition/base/dev-host/vite'

// The kit package is served from wherever a host puts it, so every asset path is relative.
export default defineConfig({
  base: './',
  // devHostWorkspace serves the dev host's lent workspace (the media the sample links) to the engine's ranged reads.
  plugins: [react(), devHostWorkspace()],
  resolve: {
    // One React for the page, also when KITION_LINK=1 links the kition-base and Tessera checkouts.
    dedupe: ['react', 'react-dom'],
  },
  optimizeDeps: {
    exclude: ['@kition/base'],
    // The excluded SDK's editor imports Tessera's UI library, which reaches a CommonJS shim (through
    // radix-ui): pre-bundle the library, and the shim as the SDK finds it, or the page cannot import it.
    include: ['@kition/tessera/ui', '@kition/base > use-sync-external-store/shim'],
  },
  worker: { format: 'es' },
  server: {
    port: 5189,
    fs: { allow: [fileURLToPath(new URL('..', import.meta.url)), fileURLToPath(new URL('../target', import.meta.url))] },
  },
  build: {
    outDir: 'dist',
    rollupOptions: { input: { index: fileURLToPath(new URL('index.html', import.meta.url)), dev: fileURLToPath(new URL('dev.html', import.meta.url)) } },
  },
})
