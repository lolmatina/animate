import "./styles/index.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { EditorPage } from "@/pages/editor";
import { initialDocument } from "@/shared/config";
import { Engine, EngineProvider } from "@/shared/engine";
import { TooltipProvider } from "@/shared/ui";

function Failure({ message }: { message: string }) {
  return (
    <div className="grid h-full place-items-center p-8">
      <div className="max-w-md text-center">
        <h1 className="mb-2 text-base font-semibold">The editor could not start</h1>
        <p className="text-muted-foreground" role="alert">
          {message}
        </p>
      </div>
    </div>
  );
}

async function start() {
  const root = createRoot(document.getElementById("root")!);
  let engine: Engine;
  try {
    engine = await Engine.create(await initialDocument());
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    root.render(
      <Failure
        message={
          message.includes("WebGL2")
            ? "This browser has no WebGL2, which the editor needs. Try a current Chrome, Edge, Firefox or Safari."
            : message
        }
      />,
    );
    return;
  }
  // For browser tests and debugging.
  (window as unknown as { editor: Engine }).editor = engine;
  root.render(
    <StrictMode>
      <EngineProvider engine={engine}>
        <TooltipProvider delayDuration={500}>
          <EditorPage />
        </TooltipProvider>
      </EngineProvider>
    </StrictMode>,
  );
}

void start();
