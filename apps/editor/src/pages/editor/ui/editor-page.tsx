import { useEffect, useState, type ReactNode } from "react";
import { Link, useParams } from "react-router";

import { useAnimate } from "@/entities/animation";
import { useProjectMeta } from "@/entities/project";
import { useAutosave } from "@/features/autosave";
import { useClipboardShortcuts, useStructureShortcuts } from "@/features/edit-structure";
import { useExportShortcut } from "@/features/export-runtime";
import { ImportSvgDialog, useImportSvgShortcut } from "@/features/import-svg";
import { useProjectFileShortcuts } from "@/features/open-save-project";
import { usePlaybackShortcuts } from "@/features/playback";
import { useShortcuts } from "@/features/shortcuts";
import { useApplyViewOptions, useViewOptions } from "@/features/view-options";
import { EngineProvider, loadEngine, type Engine } from "@/shared/engine";
import { projectStore } from "@/shared/lib";
import { Button, SidePanel } from "@/shared/ui";
import { Inspector } from "@/widgets/inspector";
import { LayersPanel } from "@/widgets/layers-panel";
import { CurvesPanel } from "@/widgets/curves";
import { StatusBar } from "@/widgets/status-bar";
import { Timeline } from "@/widgets/timeline";
import { Toolbar } from "@/widgets/toolbar";
import { Viewport } from "@/widgets/viewport";

type Loading =
  | { state: "loading" }
  | { state: "ready"; id: string; engine: Engine }
  | { state: "missing" }
  | { state: "error"; message: string };

function Message({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="grid h-full place-items-center p-8">
      <div className="flex max-w-md flex-col items-center gap-3 text-center">
        <h1 className="text-base font-semibold">{title}</h1>
        {children}
        <Button asChild variant="secondary" size="sm">
          <Link to="/projects">All projects</Link>
        </Button>
      </div>
    </div>
  );
}

/** The workspace of one open project. */
function Workspace({ id }: { id: string }) {
  const meta = useProjectMeta(id);
  const name = meta.state === "ready" && meta.value ? meta.value.name : "Untitled";
  useAutosave(id);
  useShortcuts();
  useStructureShortcuts();
  usePlaybackShortcuts();
  useClipboardShortcuts();
  useApplyViewOptions();
  useProjectFileShortcuts(id, name);
  useExportShortcut(name);
  useImportSvgShortcut();
  const animate = useAnimate();
  const view = useViewOptions();
  useEffect(() => {
    document.title = `${name} · AniMate`;
  }, [name]);

  return (
    <div className="flex h-full flex-col">
      <Toolbar project={{ id, name }} />
      <main className="flex min-h-0 flex-1">
        <SidePanel
          side="left"
          label="Resize layers panel"
          defaultWidth={240}
          minWidth={180}
          maxWidth={480}
          storageKey="animate.layersWidth"
        >
          <LayersPanel />
        </SidePanel>
        <Viewport />
        <SidePanel
          side="right"
          label="Resize inspector"
          defaultWidth={256}
          minWidth={220}
          maxWidth={480}
          storageKey="animate.inspectorWidth"
        >
          <Inspector />
        </SidePanel>
      </main>
      {animate.on && view.curves && (
        <SidePanel
          side="bottom"
          label="Resize curves panel"
          defaultWidth={220}
          minWidth={120}
          maxWidth={600}
          storageKey="animate.curvesHeight"
        >
          <CurvesPanel />
        </SidePanel>
      )}
      {animate.on && (
        <SidePanel
          side="bottom"
          label="Resize timeline"
          defaultWidth={240}
          minWidth={120}
          maxWidth={560}
          storageKey="animate.timelineHeight"
        >
          <Timeline />
        </SidePanel>
      )}
      <StatusBar />
      <ImportSvgDialog />
    </div>
  );
}

/** `/projects/:id`: loads the project into the editor engine. */
export function EditorPage() {
  const { id = "" } = useParams();
  const [loading, setLoading] = useState<Loading>({ state: "loading" });

  useEffect(() => {
    let live = true;
    setLoading({ state: "loading" });
    void (async () => {
      const record = await projectStore().get(id);
      if (!record) {
        if (live) setLoading({ state: "missing" });
        return;
      }
      const engine = await loadEngine(record.data);
      // For browser tests and debugging.
      (window as unknown as { editor: Engine }).editor = engine;
      if (live) setLoading({ state: "ready", id, engine });
    })().catch((err: unknown) => {
      const message = err instanceof Error ? err.message : String(err);
      if (live) setLoading({ state: "error", message });
    });
    return () => {
      live = false;
    };
  }, [id]);

  switch (loading.state) {
    case "loading":
      return null;
    case "missing":
      return (
        <Message title="Project not found">
          <p className="text-muted-foreground">It may have been deleted, or saved in another browser.</p>
        </Message>
      );
    case "error":
      return (
        <Message title="This project could not be opened">
          <p className="text-muted-foreground" role="alert">
            {loading.message.includes("WebGL2")
              ? "This browser has no WebGL2, which the editor needs. Try a current Chrome, Edge, Firefox or Safari."
              : loading.message}
          </p>
        </Message>
      );
    case "ready":
      // Another project's workspace unmounts (and autosaves) first.
      return loading.id === id ? (
        <EngineProvider engine={loading.engine}>
          <Workspace key={id} id={id} />
        </EngineProvider>
      ) : null;
  }
}
