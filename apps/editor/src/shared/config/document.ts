// The document the editor opens until projects exist (milestone 4).
import starter from "./starter.json?raw";

/** Repository fixtures, for `?fixture=<name>` in dev and test builds. */
const fixtures: Record<string, () => Promise<string>> =
  import.meta.env.DEV || import.meta.env.VITE_FIXTURES
    ? import.meta.glob<string>("../../../../../fixtures/*.json", {
        query: "?raw",
        import: "default",
      })
    : {};

function fixturePath(name: string): string | undefined {
  return Object.keys(fixtures).find((path) => path.endsWith(`/${name}.json`));
}

/** The starter document, or the fixture named by `?fixture=` when available. */
export async function initialDocument(search = location.search): Promise<string> {
  const name = new URLSearchParams(search).get("fixture");
  const path = name ? fixturePath(name) : undefined;
  if (name && !path) throw new Error(`No fixture named "${name}" in this build.`);
  return path ? fixtures[path]!() : starter;
}
