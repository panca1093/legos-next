import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
import { legosDesignSystem } from './vite-design-system.ts';

export default defineConfig({
  plugins: [legosDesignSystem(), react(), tailwindcss()],
  server: { host: '127.0.0.1', port: 3000, strictPort: true },
});
