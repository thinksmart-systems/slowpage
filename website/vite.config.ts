import { cloudflare } from '@cloudflare/vite-plugin'
import solid from '@solidjs/vite-plugin'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'

const __dirname = path.dirname(fileURLToPath(import.meta.url))

export default defineConfig({
  plugins: [solid(), cloudflare()],
  resolve: {
    dedupe: ['solid-js', '@solidjs/web'],
  },
  server: {
    fs: {
      allow: [__dirname, path.resolve(__dirname, '..')],
    },
  },
})
