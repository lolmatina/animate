// The local browser test run (`pnpm test` in this package), in the order CI
// runs its steps, so timed tests never share the machine with other tests:
//   1. snapshots and editor, in parallel workers;
//   2. stress, alone (`--no-deps`: the snapshots already ran).
// Every step runs even when an earlier one fails; the exit code is non-zero
// if any failed. Extra arguments go to every step (for example
// `--reporter=dot`); a filter that matches nothing in a step fails that step.
//
// A bare `playwright test` still runs everything, but its `dependencies`
// only order stress after the snapshots, so stress can overlap the editor
// tests.
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { delimiter, dirname, join } from "node:path";

const cli = join(
  dirname(createRequire(import.meta.url).resolve("@playwright/test/package.json")),
  "cli.js",
);

// The config's web servers run `vite`: put this package's binaries on the
// path, as a pnpm script does, so `node run.mjs` works on its own too.
// (Windows spells the variable `Path`.)
const env = { ...process.env };
const pathKey = Object.keys(env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";
env[pathKey] = [join(import.meta.dirname, "node_modules", ".bin"), env[pathKey]].join(delimiter);

const steps = [
  { name: "snapshots + editor", args: ["--project=snapshots", "--project=editor"] },
  { name: "stress", args: ["--project=stress", "--no-deps"] },
  // Milestone 9 step 2: { name: "editor-perf", args: ["--project=editor-perf", "--no-deps"] },
];

const extra = process.argv.slice(2);
const results = [];
for (const step of steps) {
  console.log(`\n=== ${step.name} ===\n`);
  const run = spawnSync(process.execPath, [cli, "test", ...step.args, ...extra], {
    cwd: import.meta.dirname,
    env,
    stdio: "inherit",
  });
  results.push({ name: step.name, ok: run.status === 0 });
}

console.log("");
for (const r of results) console.log(`${r.ok ? "passed" : "FAILED"}  ${r.name}`);
process.exit(results.every((r) => r.ok) ? 0 : 1);
