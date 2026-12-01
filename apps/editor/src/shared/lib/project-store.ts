// Where projects live: the `ProjectStore` interface (README, "Infrastructure")
// and its IndexedDB implementation. A backend can implement the same
// interface later without changing the editor.

export interface ProjectMeta {
  id: string;
  name: string;
  /** Milliseconds since the epoch. */
  created: number;
  modified: number;
  /** Size of the project file in characters. */
  size: number;
}

export interface ProjectRecord {
  meta: ProjectMeta;
  /** The project file (format v1 JSON with editor data). */
  data: string;
}

export interface ProjectStore {
  /** Every project, most recently modified first. */
  list(): Promise<ProjectMeta[]>;
  get(id: string): Promise<ProjectRecord | null>;
  create(name: string, data: string): Promise<ProjectMeta>;
  /** Replaces a project's file. Fails for an unknown project. */
  save(id: string, data: string): Promise<ProjectMeta>;
  rename(id: string, name: string): Promise<ProjectMeta>;
  duplicate(id: string, name: string): Promise<ProjectMeta>;
  delete(id: string): Promise<void>;
  /** Called after every change made through this store. */
  subscribe(listener: () => void): () => void;
}

const DB_NAME = "animate";
const DB_VERSION = 1;
/** Project metadata, so listing never reads the files. */
const META = "projects";
/** Project files by ID. */
const DATA = "files";

function promised<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("IndexedDB request failed"));
  });
}

function completed(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error ?? new Error("IndexedDB transaction failed"));
    tx.onabort = () => reject(tx.error ?? new Error("IndexedDB transaction aborted"));
  });
}

export class IndexedDbProjectStore implements ProjectStore {
  private db: Promise<IDBDatabase> | undefined;
  private listeners = new Set<() => void>();
  private persistAsked = false;

  constructor(
    private readonly factory: IDBFactory = indexedDB,
    private readonly now: () => number = Date.now,
  ) {}

  private open(): Promise<IDBDatabase> {
    this.db ??= new Promise((resolve, reject) => {
      const request = this.factory.open(DB_NAME, DB_VERSION);
      request.onupgradeneeded = () => {
        const db = request.result;
        if (!db.objectStoreNames.contains(META)) db.createObjectStore(META, { keyPath: "id" });
        if (!db.objectStoreNames.contains(DATA)) db.createObjectStore(DATA);
      };
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => {
        this.db = undefined;
        reject(request.error ?? new Error("Could not open the project database"));
      };
    });
    return this.db;
  }

  /** Runs `body` in one transaction over both stores. */
  private async write<T>(body: (meta: IDBObjectStore, data: IDBObjectStore) => Promise<T>) {
    const db = await this.open();
    const tx = db.transaction([META, DATA], "readwrite");
    const done = completed(tx);
    let result: T;
    try {
      result = await body(tx.objectStore(META), tx.objectStore(DATA));
    } catch (err) {
      done.catch(() => {});
      try {
        tx.abort();
      } catch {
        // Already finished.
      }
      throw err;
    }
    await done;
    this.askPersistence();
    for (const l of [...this.listeners]) l();
    return result;
  }

  /** Asks once for storage that the browser won't evict (design doc §7.3). */
  private askPersistence() {
    if (this.persistAsked) return;
    this.persistAsked = true;
    void globalThis.navigator?.storage?.persist?.().catch(() => false);
  }

  async list(): Promise<ProjectMeta[]> {
    const db = await this.open();
    const all = await promised<ProjectMeta[]>(
      db.transaction(META).objectStore(META).getAll(),
    );
    return all.sort((a, b) => b.modified - a.modified);
  }

  async get(id: string): Promise<ProjectRecord | null> {
    const db = await this.open();
    const tx = db.transaction([META, DATA]);
    const [meta, data] = await Promise.all([
      promised<ProjectMeta | undefined>(tx.objectStore(META).get(id)),
      promised<string | undefined>(tx.objectStore(DATA).get(id)),
    ]);
    return meta && data !== undefined ? { meta, data } : null;
  }

  create(name: string, data: string): Promise<ProjectMeta> {
    const time = this.now();
    const meta: ProjectMeta = {
      id: crypto.randomUUID(),
      name,
      created: time,
      modified: time,
      size: data.length,
    };
    return this.write(async (metas, files) => {
      metas.add(meta);
      files.add(data, meta.id);
      return meta;
    });
  }

  private update(id: string, change: (meta: ProjectMeta) => ProjectMeta, data?: string) {
    return this.write(async (metas, files) => {
      const current = await promised<ProjectMeta | undefined>(metas.get(id));
      if (!current) throw new Error("This project no longer exists.");
      const next = change(current);
      metas.put(next);
      if (data !== undefined) files.put(data, id);
      return next;
    });
  }

  save(id: string, data: string): Promise<ProjectMeta> {
    return this.update(
      id,
      (m) => ({ ...m, modified: this.now(), size: data.length }),
      data,
    );
  }

  rename(id: string, name: string): Promise<ProjectMeta> {
    return this.update(id, (m) => ({ ...m, name, modified: this.now() }));
  }

  async duplicate(id: string, name: string): Promise<ProjectMeta> {
    const source = await this.get(id);
    if (!source) throw new Error("This project no longer exists.");
    return this.create(name, source.data);
  }

  delete(id: string): Promise<void> {
    return this.write(async (metas, files) => {
      metas.delete(id);
      files.delete(id);
    });
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }
}

let shared: ProjectStore | undefined;

/** The app's project store. */
export function projectStore(): ProjectStore {
  shared ??= new IndexedDbProjectStore();
  return shared;
}
