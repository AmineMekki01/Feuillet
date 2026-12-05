import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  // Tauri expects a fixed port and shows Rust errors in the same terminal.
  clearScreen: false,
  // The license notices are one large text chunk, loaded only on demand.
  build: { chunkSizeWarningLimit: 800 },
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
