import { defineConfig } from 'vite';
import { frontendEntries, resolveVersion } from './tools/version.mjs';
import vue from '@vitejs/plugin-vue';
import tailwindcss from '@tailwindcss/vite';
export default defineConfig({
  define:{__VESIVO_VERSION__:JSON.stringify(resolveVersion().label)},
  plugins:[vue(),tailwindcss()], clearScreen:false,
  server:{port:1428,strictPort:true},
  build:{target:'safari17',sourcemap:false,rollupOptions:{input:[...frontendEntries]}},
});
