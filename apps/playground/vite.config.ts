import { defineConfig } from "vite";

// Two pages: the single-file player (index) and the <ani-mate> grid.
export default defineConfig({
  build: {
    rollupOptions: {
      input: { index: "index.html", elements: "elements.html" },
    },
  },
});
