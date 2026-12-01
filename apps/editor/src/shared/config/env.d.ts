/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Set by `vite build --mode fixtures` (`.env.fixtures`). */
  readonly VITE_FIXTURES?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
