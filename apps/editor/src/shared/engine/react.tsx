import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import type { EditorApp } from "../../../wasm/editor.js";
import type { Engine } from "./engine";
import type { Status, Topic } from "./store";

const EngineContext = createContext<Engine | null>(null);

export function EngineProvider({ engine, children }: { engine: Engine; children: ReactNode }) {
  return <EngineContext value={engine}>{children}</EngineContext>;
}

export function useEngine(): Engine {
  const engine = useContext(EngineContext);
  if (!engine) throw new Error("useEngine outside EngineProvider");
  return engine;
}

/** A version string that changes with `topic`. */
export function useTopic(topic: Topic): string {
  const { store } = useEngine();
  return useSyncExternalStore(
    (listener) => store.subscribe(topic, listener),
    () => store.version(topic),
  );
}

/** A version string that changes with any of `topics`. */
export function useTopics(topics: readonly Topic[]): string {
  const { store } = useEngine();
  const joined = topics.join("\n");
  const subscribe = useCallback(
    (listener: () => void) => {
      const offs = joined.split("\n").map((t) => store.subscribe(t, listener));
      return () => offs.forEach((off) => off());
    },
    [store, joined],
  );
  const snapshot = useCallback(
    () =>
      joined
        .split("\n")
        .map((t) => store.version(t))
        .join("|"),
    [store, joined],
  );
  return useSyncExternalStore(subscribe, snapshot);
}

/**
 * A JSON query, re-run when `topic` (or any of several topics) changes.
 * `key` names the query's arguments (the query function itself may be a
 * new closure every render).
 */
export function useQuery<T>(
  topic: Topic | readonly Topic[],
  key: string,
  read: (app: EditorApp) => string,
): T {
  const engine = useEngine();
  const version = useTopics(typeof topic === "string" ? [topic] : topic);
  return useMemo(() => JSON.parse(read(engine.app)) as T, [engine, version, key]);
}

/** The status bar's message. */
export function useStatus(): Status | null {
  const { store } = useEngine();
  useTopic("status");
  return store.status;
}
