// Opening and saving files: the File System Access API where available
// (Chromium), `<input type="file">` and downloads elsewhere (design doc §7.3).

/** The parts of the File System Access API used here (not in lib.dom yet). */
export interface FileHandle {
  readonly name: string;
  getFile(): Promise<File>;
  createWritable(): Promise<{ write(data: string): Promise<void>; close(): Promise<void> }>;
}

interface FilePickerType {
  description: string;
  accept: Record<string, string[]>;
}

interface PickerWindow {
  showOpenFilePicker?(options: {
    types?: FilePickerType[];
    excludeAcceptAllOption?: boolean;
    multiple?: boolean;
  }): Promise<FileHandle[]>;
  showSaveFilePicker?(options: {
    suggestedName?: string;
    types?: FilePickerType[];
  }): Promise<FileHandle>;
}

const picker = () => window as unknown as PickerWindow;

export const PROJECT_FILE: FilePickerType = {
  description: "AniMate project",
  accept: { "application/json": [".animate"] },
};
export const RUNTIME_FILE: FilePickerType = {
  description: "AniMate runtime file",
  accept: { "application/json": [".anim"] },
};
const OPENABLE: FilePickerType = {
  description: "AniMate files",
  accept: { "application/json": [".animate", ".anim", ".json"] },
};

const SVG_FILE: FilePickerType = {
  description: "SVG image",
  accept: { "image/svg+xml": [".svg"] },
};

export interface OpenedFile {
  name: string;
  text: string;
  /** Present when the file can be saved in place. */
  handle?: FileHandle;
}

/** A file read as bytes (SVG import). */
export interface OpenedBytes {
  name: string;
  bytes: Uint8Array;
}

function isAbort(err: unknown): boolean {
  return err instanceof DOMException && err.name === "AbortError";
}

/**
 * Asks for one file: the File System Access picker, else `<input
 * type="file">` with `accept`. Null when the user cancels.
 */
async function pickFile(
  type: FilePickerType,
  accept: string,
): Promise<{ file: File; handle?: FileHandle } | null> {
  const show = picker().showOpenFilePicker;
  if (show) {
    try {
      const [handle] = await show.call(window, { types: [type] });
      if (!handle) return null;
      return { file: await handle.getFile(), handle };
    } catch (err) {
      if (isAbort(err)) return null;
      throw err;
    }
  }
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = accept;
    input.addEventListener("change", () => {
      const file = input.files?.[0];
      resolve(file ? { file } : null);
    });
    input.addEventListener("cancel", () => resolve(null));
    input.click();
  });
}

/** Asks for a project or runtime file. Null when the user cancels. */
export async function openFile(): Promise<OpenedFile | null> {
  const picked = await pickFile(OPENABLE, ".animate,.anim,.json,application/json");
  if (!picked) return null;
  return { name: picked.file.name, text: await picked.file.text(), handle: picked.handle };
}

/** Asks for an SVG file. Null when the user cancels. */
export async function openSvgFile(): Promise<OpenedBytes | null> {
  const picked = await pickFile(SVG_FILE, ".svg,image/svg+xml");
  if (!picked) return null;
  return { name: picked.file.name, bytes: new Uint8Array(await picked.file.arrayBuffer()) };
}

/** How a save went. */
export type SaveResult =
  | { kind: "saved"; handle: FileHandle }
  | { kind: "downloaded" }
  | { kind: "cancelled" };

/**
 * Writes `text` to `handle`, or asks where to save it (`suggestedName`).
 * Without the File System Access API, downloads it instead.
 */
export async function saveFile(
  text: string,
  options: { suggestedName: string; type: FilePickerType; handle?: FileHandle },
): Promise<SaveResult> {
  const show = picker().showSaveFilePicker;
  let handle = options.handle;
  if (!handle && show) {
    try {
      handle = await show.call(window, {
        suggestedName: options.suggestedName,
        types: [options.type],
      });
    } catch (err) {
      if (isAbort(err)) return { kind: "cancelled" };
      throw err;
    }
  }
  if (handle) {
    const writable = await handle.createWritable();
    await writable.write(text);
    await writable.close();
    return { kind: "saved", handle };
  }
  download(text, options.suggestedName);
  return { kind: "downloaded" };
}

function download(text: string, name: string) {
  const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** A file name without characters file systems reject. */
export function fileName(name: string, extension: string): string {
  const base = name.replace(/[\\/:*?"<>|]+/g, " ").trim() || "Untitled";
  return `${base}${extension}`;
}

/** `name.ext` → `name`. */
export function baseName(file: string): string {
  return file.replace(/\.(animate|anim|json)$/i, "");
}
