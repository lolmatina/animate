// Parsed files, shared by every instance created from them. Keyed by
// absolute URL (`src`), by string value (`data` string) or by object
// identity (`data` object); freed when the last instance is destroyed.
import type { Engine } from "./wasm";

interface Entry {
  handle: Promise<number>;
  refs: number;
}

const cache = new Map<unknown, Entry>();

/** Returns the file handle for `key`, reading and parsing it if needed. */
export async function acquireFile(
  engine: Engine,
  key: unknown,
  read: () => Promise<string>,
): Promise<number> {
  let entry = cache.get(key);
  if (!entry) {
    const created: Entry = {
      refs: 0,
      handle: read().then((json) => engine.load_file(json)),
    };
    // A failed load is not cached, so a later load can retry.
    created.handle.catch(() => {
      if (cache.get(key) === created) cache.delete(key);
    });
    cache.set(key, created);
    entry = created;
  }
  entry.refs++;
  try {
    return await entry.handle;
  } catch (err) {
    entry.refs--;
    throw err;
  }
}

/** Drops one reference; the last one frees the file. */
export function releaseFile(engine: Engine, key: unknown): void {
  const entry = cache.get(key);
  if (!entry || --entry.refs > 0) return;
  cache.delete(key);
  entry.handle.then(
    (handle) => engine.free_file(handle),
    () => {},
  );
}
