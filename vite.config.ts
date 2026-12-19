import { defineConfig } from 'vite'

export default defineConfig({
  build: { assetsInlineLimit: 0 },
  server: {
    fs: { deny: ['.env', '.env.*', '*.{crt,pem}', '**/.git/**', '**/data/**', '**/.sdk/**', '**/src-tauri/**'] },
    watch: { ignored: ['**/src-tauri/**', '**/data/**', '**/.sdk/**'] }
  }
})