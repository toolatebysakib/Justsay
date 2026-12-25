import { defineConfig } from 'vite';

// The pill demo of the website, made from the drawing code of the app.
export default defineConfig({
  publicDir: false,
  build: {
    outDir: '../website/public',
    emptyOutDir: false,
    lib: { entry: 'src/glass/siteDemo.ts', formats: ['iife'], name: 'pillDemo', fileName: () => 'pill-demo.js' },
  },
});
