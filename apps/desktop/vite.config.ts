import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  // Fonts must stay files: the CSP allows fonts from 'self' only, not data: URIs.
  build: { assetsInlineLimit: 0, chunkSizeWarningLimit: 600, target: "es2022", modulePreload: { polyfill: false } },
  test: { environment: "node", include: ["src/**/*.test.ts"] },
});
