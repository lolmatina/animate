// One <ani-mate> per fixture. The pickers change attributes on every
// element: renderer reloads, fit applies live.
import "@ani-mate/element";
import type { Fit, Renderer } from "@ani-mate/runtime";

// Fixture URLs, keyed by file name.
const fixtures = Object.entries(
  import.meta.glob<string>("../../../fixtures/*.json", {
    query: "?url",
    import: "default",
    eager: true,
  }),
).map(([path, url]) => [path.split("/").pop()!.replace(".json", ""), url] as const);

const grid = document.querySelector<HTMLDivElement>("#grid")!;
const rendererSelect = document.querySelector<HTMLSelectElement>("#renderer")!;
const fitSelect = document.querySelector<HTMLSelectElement>("#fit")!;

for (const [name, url] of fixtures) {
  const figure = document.createElement("figure");
  const element = document.createElement("ani-mate");
  element.src = url;
  const caption = document.createElement("figcaption");
  const label = document.createElement("span");
  label.textContent = name;
  const status = document.createElement("span");
  status.textContent = "loading";
  caption.append(label, status);
  element.addEventListener("load", () => {
    status.textContent = element.instance?.renderer ?? "";
  });
  element.addEventListener("error", (e) => {
    status.textContent = `error: ${e.detail}`;
  });
  figure.append(element, caption);
  grid.append(figure);
}

const elements = () => grid.querySelectorAll("ani-mate");
rendererSelect.onchange = () => {
  for (const el of elements()) el.renderer = rendererSelect.value as Renderer;
};
fitSelect.onchange = () => {
  for (const el of elements()) el.fit = fitSelect.value as Fit;
};
