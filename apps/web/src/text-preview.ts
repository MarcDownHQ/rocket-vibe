export const TEXT_PREVIEW_LINES = 8;
export const TEXT_EXPANDED_LINES = 200;
const TEXT_LINE_CHARS = 1000;

export interface TextPreview {
  lines: string[];
  more: boolean;
}

export function textPreview(bytes: Uint8Array): TextPreview | undefined {
  if (bytes.subarray(0, 8 * 1024).includes(0)) return undefined;
  const body =
    bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf
      ? bytes.subarray(3)
      : bytes;
  let text = new TextDecoder("utf-8", { ignoreBOM: true })
    .decode(body)
    .replace(/\r\n?/g, "\n")
    .replaceAll("\t", "    ");
  if (text.endsWith("\n")) text = text.slice(0, -1);
  if (!text.trim()) return undefined;
  const all = text.split("\n");
  const lines = all.slice(0, TEXT_EXPANDED_LINES).map((line) => {
    if (line.length <= TEXT_LINE_CHARS) return line;
    const chars = Array.from(line);
    return chars.length > TEXT_LINE_CHARS
      ? chars.slice(0, TEXT_LINE_CHARS).join("") + "…"
      : line;
  });
  return { lines, more: all.length > TEXT_EXPANDED_LINES };
}

export function shownText(preview: TextPreview, expanded: boolean): string {
  const lines = preview.lines.slice(
    0,
    expanded ? TEXT_EXPANDED_LINES : TEXT_PREVIEW_LINES,
  );
  return lines.join("\n") + (expanded && preview.more ? "\n…" : "");
}

export const textFolds = (preview: TextPreview): boolean =>
  preview.lines.length > TEXT_PREVIEW_LINES || preview.more;
