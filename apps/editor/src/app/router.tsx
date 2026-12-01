import { createBrowserRouter, Navigate } from "react-router";

/** Shown while the first page's code loads: nothing (it takes a moment). */
function Loading() {
  return null;
}

/**
 * Routes. Pages load lazily, so the editor's code and wasm load only on the
 * editor route.
 *
 * - `/`: reserved for the landing page (later); goes to the projects for now.
 * - `/projects`: the projects saved in this browser.
 * - `/projects/new`: creates a project and opens it (`?fixture=<name>` in
 *   dev and test builds).
 * - `/projects/:id`: the editor.
 */
export const router = createBrowserRouter([
  {
    HydrateFallback: Loading,
    children: [
      { path: "/", element: <Navigate to="/projects" replace /> },
      {
        path: "/projects",
        lazy: async () => ({ Component: (await import("@/pages/projects")).ProjectsPage }),
      },
      {
        path: "/projects/new",
        lazy: async () => ({ Component: (await import("@/pages/projects")).NewProjectPage }),
      },
      {
        path: "/projects/:id",
        lazy: async () => ({ Component: (await import("@/pages/editor")).EditorPage }),
      },
      { path: "*", element: <Navigate to="/" replace /> },
    ],
  },
]);
