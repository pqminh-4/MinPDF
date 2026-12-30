import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import fs from 'node:fs';
import path from 'node:path';

const host = process.env.TAURI_DEV_HOST;

function collectRelativeUrls(rootDir: string, subDir: string, exts: Set<string>): string[] {
  const dir = path.join(rootDir, subDir);
  if (!fs.existsSync(dir)) return [];
  const results: string[] = [];
  const walk = (current: string) => {
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const full = path.join(current, entry.name);
      if (entry.isDirectory()) {
        walk(full);
      } else if (exts.has(path.extname(entry.name).toLowerCase())) {
        const rel = '/' + path.relative(rootDir, full).replace(/\\/g, '/');
        results.push(rel);
      }
    }
  };
  walk(dir);
  return results.sort();
}

/** P2-13: Injects hashed Vite build assets + offline OCR assets into dist/sw.js for 100% offline PWA reload */
function minpdfSwPrecachePlugin(): Plugin {
  let outDir = path.resolve(__dirname, 'dist');
  return {
    name: 'minpdf-sw-precache',
    apply: 'build',
    configResolved(cfg) {
      outDir = path.resolve(cfg.root, cfg.build.outDir);
    },
    closeBundle() {
      const swPath = path.join(outDir, 'sw.js');
      if (!fs.existsSync(swPath)) return;
      const assetUrls = collectRelativeUrls(
        outDir,
        'assets',
        new Set(['.js', '.mjs', '.css', '.wasm'])
      );
      const ocrUrls = collectRelativeUrls(
        outDir,
        'ocr',
        new Set(['.js', '.wasm', '.gz'])
      );
      const injected = JSON.stringify([...assetUrls, ...ocrUrls], null, 2);
      const source = fs.readFileSync(swPath, 'utf8');
      fs.writeFileSync(
        swPath,
        source.replace('/*__MINPDF_PRECACHE_ASSETS__*/ []', injected),
        'utf8'
      );
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), minpdfSwPrecachePlugin()],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src'),
    },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || '127.0.0.1',
    hmr: host
      ? {
          protocol: 'ws',
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
  optimizeDeps: {
    exclude: ['pdfjs-dist'],
  },
  worker: {
    format: 'es',
  },
  build: {
    target: 'es2022',
    minify: !process.env.TAURI_ENV_DEBUG ? 'esbuild' : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes('node_modules/pdfjs-dist')) return 'pdfjs';
          if (id.includes('node_modules/@cantoo/pdf-lib') || id.includes('node_modules/fontkit')) {
            return 'pdf-lib';
          }
          if (id.includes('node_modules/node-forge')) return 'forge';
          if (id.includes('node_modules/tesseract.js')) return 'tesseract';
          if (id.includes('node_modules/jszip')) return 'jszip';
          if (
            id.includes('node_modules/react/') ||
            id.includes('node_modules/react-dom/') ||
            id.includes('node_modules/zustand') ||
            id.includes('node_modules/immer')
          ) {
            return 'react-vendor';
          }
          if (id.includes('node_modules/lucide-react')) return 'lucide';
          return undefined;
        },
      },
    },
  },
});
