/// <reference types="vitest/config" />
import { fileURLToPath } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
  },
  // `?fixture=<name>` reads the repository's fixtures (dev and test builds).
  server: { fs: { allow: ["../.."] } },
  test: {
    include: ["src/**/*.test.ts"],
  },
});
