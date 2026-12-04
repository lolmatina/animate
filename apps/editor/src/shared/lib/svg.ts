// Recognizing SVG in files and clipboard text (SVG import, design doc
// "Milestone 8 plan").

/**
 * True when `text` is an SVG document: it starts with `<svg`, or with an
 * XML declaration, doctype or comments followed by `<svg` somewhere.
 */
export function looksLikeSvg(text: string): boolean {
  const t = text.trimStart();
  if (/^<svg[\s>/]/i.test(t)) return true;
  return /^<(\?xml|!--|!doctype)/i.test(t) && /<svg[\s>/]/i.test(t);
}

/** True for an SVG file, by MIME type or extension. */
export function isSvgFile(file: { name: string; type: string }): boolean {
  return file.type === "image/svg+xml" || /\.svg$/i.test(file.name);
}
