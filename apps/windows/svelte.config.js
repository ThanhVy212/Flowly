import adapter from '@sveltejs/adapter-static';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

/** @type {import('@sveltejs/kit').Config} */
const config = {
  preprocess: vitePreprocess(),
  kit: {
    // SPA build: Tauri serves the files from disk, there is no Node server.
    adapter: adapter({ fallback: 'index.html' })
  }
};

export default config;
