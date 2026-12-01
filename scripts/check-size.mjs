// Fails if the runtime (wasm + JS glue) exceeds the gzipped size budget.
// Run after `pnpm build:wasm` (release build). Also reports the editor wasm
// when built (`pnpm build:editor-wasm`): a soft budget, warning only.
import { readFileSync, existsSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { join } from "node:path";

const BUDGET_BYTES = 200 * 1024;
const dir = "packages/runtime/wasm";
const files = ["runtime_bg.wasm", "runtime.js"];

let total = 0;
for (const name of files) {
  const path = join(dir, name);
  if (!existsSync(path)) {
    console.error(`missing ${path}: run \`pnpm build:wasm\` first`);
    process.exit(1);
  }
  const raw = readFileSync(path);
  const gz = gzipSync(raw, { level: 9 }).length;
  total += gz;
  console.log(`${name.padEnd(18)} ${kb(raw.length).padStart(10)} raw ${kb(gz).padStart(10)} gzip`);
}

const pct = ((total / BUDGET_BYTES) * 100).toFixed(1);
console.log(`total gzip: ${kb(total)} / ${kb(BUDGET_BYTES)} (${pct}%)`);
if (total > BUDGET_BYTES) {
  console.error("runtime size budget exceeded");
  process.exit(1);
}

// Editor (design doc §8.3): reported, warning above 2 MB gzipped.
const EDITOR_SOFT_BYTES = 2 * 1024 * 1024;
const editor = "apps/editor/wasm/editor_bg.wasm";
if (existsSync(editor)) {
  const raw = readFileSync(editor);
  const gz = gzipSync(raw, { level: 9 }).length;
  console.log(`editor_bg.wasm     ${kb(raw.length).padStart(10)} raw ${kb(gz).padStart(10)} gzip (soft budget ${kb(EDITOR_SOFT_BYTES)})`);
  if (gz > EDITOR_SOFT_BYTES) {
    const warning = "editor wasm is above its soft size budget";
    console.warn(process.env.CI ? `::warning::${warning}` : `warning: ${warning}`);
  }
}

function kb(bytes) {
  return `${(bytes / 1024).toFixed(1)} KB`;
}
