import { describe, expect, it } from "vitest";

import { isSvgFile, looksLikeSvg } from "@/shared/lib";

import { COPY_MARKER, pasteSource } from "./paste";

const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>';

function data(entries: Record<string, string>) {
  return { getData: (type: string) => entries[type] ?? "" };
}

describe("looksLikeSvg", () => {
  it("accepts SVG documents", () => {
    expect(looksLikeSvg(SVG)).toBe(true);
    expect(looksLikeSvg(`  \n${SVG}`)).toBe(true);
    expect(looksLikeSvg(`<?xml version="1.0"?>\n<!-- logo -->\n${SVG}`)).toBe(true);
    expect(looksLikeSvg(`<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x">${SVG}`)).toBe(true);
    expect(looksLikeSvg("<SVG>")).toBe(true);
  });

  it("rejects other text", () => {
    expect(looksLikeSvg("")).toBe(false);
    expect(looksLikeSvg("hello <svg>")).toBe(false);
    expect(looksLikeSvg("<svgfoo/>")).toBe(false);
    expect(looksLikeSvg('<?xml version="1.0"?><html/>')).toBe(false);
  });

  it("recognizes SVG files by type or name", () => {
    expect(isSvgFile({ name: "a.svg", type: "" })).toBe(true);
    expect(isSvgFile({ name: "a", type: "image/svg+xml" })).toBe(true);
    expect(isSvgFile({ name: "a.png", type: "image/png" })).toBe(false);
  });
});

describe("pasteSource", () => {
  it("pastes our own copy when the marker has the last token", () => {
    expect(pasteSource(data({ [COPY_MARKER]: "t2", "text/plain": SVG }), "t2")).toEqual({
      kind: "internal",
    });
  });

  it("imports SVG copied after our copy", () => {
    expect(pasteSource(data({ "text/plain": SVG }), "t2")).toEqual({ kind: "svg", text: SVG });
    expect(pasteSource(data({ [COPY_MARKER]: "t1", "text/plain": SVG }), "t2")).toEqual({
      kind: "svg",
      text: SVG,
    });
    expect(pasteSource(data({ "image/svg+xml": SVG }), null)).toEqual({ kind: "svg", text: SVG });
  });

  it("falls back to the internal clipboard", () => {
    expect(pasteSource(data({ "text/plain": "hello" }), "t1")).toEqual({ kind: "internal" });
    expect(pasteSource(data({}), null)).toEqual({ kind: "internal" });
    expect(pasteSource(null, null)).toEqual({ kind: "internal" });
  });
});
