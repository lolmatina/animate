import { useShortcuts } from "@/features/shortcuts";
import { SidePanel } from "@/shared/ui";
import { Inspector } from "@/widgets/inspector";
import { LayersPanel } from "@/widgets/layers-panel";
import { StatusBar } from "@/widgets/status-bar";
import { Toolbar } from "@/widgets/toolbar";
import { Viewport } from "@/widgets/viewport";

/** The workspace: toolbar, layers, canvas, inspector, status bar. */
export function EditorPage() {
  useShortcuts();
  return (
    <div className="flex h-full flex-col">
      <Toolbar />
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
      <StatusBar />
    </div>
  );
}
