import { defineConfig } from "vite";

// Test pages, served from a production build by `vite preview`.
export default defineConfig({
  build: {
    rollupOptions: {
      input: { snapshot: "snapshot.html", stress: "stress.html" },
    },
  },
});
