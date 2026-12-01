import { useCallback, useEffect } from "react";
import { useNavigate } from "react-router";

import { checkFile, useEngine } from "@/shared/engine";
import {
  baseName,
  fileName,
  hasMod,
  isTyping,
  openFile,
  PROJECT_FILE,
  projectStore,
  saveFile,
  type FileHandle,
} from "@/shared/lib";

/**
 * The project file each project was opened from or last saved to, so Save
 * writes in place. Kept for the session only.
 */
const handles = new Map<string, FileHandle>();

function message(err: unknown) {
  return err instanceof Error ? err.message : String(err);
}

/**
 * Asks for a project or runtime file and adds it as a new project. Returns
 * the project's ID, an error message, or null when the user cancelled.
 */
export async function importProjectFile(): Promise<{ id: string } | { error: string } | null> {
  const file = await openFile();
  if (!file) return null;
  try {
    // Rejects files that would not open, with the loader's message (for
    // example a newer format version).
    await checkFile(file.text);
  } catch (err) {
    return { error: `${file.name} could not be opened: ${message(err)}` };
  }
  const meta = await projectStore().create(baseName(file.name), file.text);
  // Saving writes back to a project file, never over a runtime file.
  if (file.handle && /\.animate$/i.test(file.name)) handles.set(meta.id, file.handle);
  return { id: meta.id };
}

/** Opens a file as a new project and goes to it; returns an error message if any. */
export function useOpenProjectFile() {
  const navigate = useNavigate();
  return useCallback(async (): Promise<string | null> => {
    try {
      const result = await importProjectFile();
      if (!result) return null;
      if ("error" in result) return result.error;
      void navigate(`/projects/${result.id}`);
      return null;
    } catch (err) {
      return message(err);
    }
  }, [navigate]);
}

/** Saving the open project to a project file (`.animate`). */
export function useSaveProjectFile(projectId: string, projectName: string) {
  const engine = useEngine();
  return useCallback(
    async (saveAs = false) => {
      const text = engine.app.project();
      try {
        const result = await saveFile(text, {
          suggestedName: fileName(projectName, ".animate"),
          type: PROJECT_FILE,
          handle: saveAs ? undefined : handles.get(projectId),
        });
        if (result.kind === "cancelled") return;
        if (result.kind === "saved") handles.set(projectId, result.handle);
        // Marks the document saved, if it did not change meanwhile.
        if (engine.app.project() === text) engine.app.save();
        engine.store.setStatus(
          result.kind === "saved" ? `Saved to ${result.handle.name}` : "Project file downloaded",
        );
      } catch (err) {
        engine.store.setStatus(`Could not save the file: ${message(err)}`, true);
      }
    },
    [engine, projectId, projectName],
  );
}

/** Ctrl/Cmd+S saves to the project file, Ctrl+Shift+S asks where, Ctrl+O opens. */
export function useProjectFileShortcuts(projectId: string, projectName: string) {
  const engine = useEngine();
  const save = useSaveProjectFile(projectId, projectName);
  const open = useOpenProjectFile();
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!hasMod(e) || e.altKey) return;
      const key = e.key.toLowerCase();
      // Ctrl+S never saves the web page, even from a field.
      if (key === "s") {
        e.preventDefault();
        void save(e.shiftKey);
      } else if (key === "o" && !e.shiftKey && !isTyping(e.target)) {
        e.preventDefault();
        void open().then((error) => error && engine.store.setStatus(error, true));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [engine, save, open]);
}
