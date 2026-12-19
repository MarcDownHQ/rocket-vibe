export type AttachmentKind = "video" | "audio" | "pdf" | "text" | "other";

export const VIDEO_POSTER_MAX_BYTES = 25 * 1024 * 1024;
export const PDF_PREVIEW_MAX_BYTES = 10 * 1024 * 1024;
export const TEXT_PREVIEW_MAX_BYTES = 256 * 1024;

const TEXT_MIMES = new Set([
  "application/json",
  "application/xml",
  "application/x-yaml",
  "application/yaml",
  "application/toml",
  "application/javascript",
  "application/x-javascript",
  "application/x-sh",
  "application/x-shellscript",
  "application/sql",
  "application/x-ndjson",
]);
const VIDEO_EXTENSIONS = new Set([
  "mp4",
  "m4v",
  "mov",
  "webm",
  "mkv",
  "ogv",
  "3gp",
]);
const AUDIO_EXTENSIONS = new Set([
  "mp3",
  "m4a",
  "aac",
  "ogg",
  "oga",
  "opus",
  "wav",
  "flac",
  "weba",
]);
const TEXT_EXTENSIONS = new Set(
  (
    "txt text md markdown log csv tsv json jsonl ndjson xml yaml yml toml ini cfg conf properties " +
    "rs py js mjs cjs ts tsx jsx java kt kts swift go rb php c h cc cpp hpp cs sh bash zsh sql html htm css " +
    "scss diff patch gradle lua pl r dart vue svelte"
  ).split(" "),
);

export function attachmentKind(
  mime: string | null | undefined,
  name: string | null | undefined,
  url = "",
): AttachmentKind {
  const type = (mime ?? "").trim().toLowerCase();
  if (
    type.includes("/") &&
    type !== "application/octet-stream" &&
    type !== "binary/octet-stream"
  ) {
    const essence = type.split(";")[0].trim();
    if (essence.startsWith("video/")) return "video";
    if (essence.startsWith("audio/")) return "audio";
    if (essence === "application/pdf") return "pdf";
    if (essence.startsWith("text/") || TEXT_MIMES.has(essence)) return "text";
    return "other";
  }
  const title = name ?? "";
  const last =
    (title.includes(".") ? title : url).split("/").at(-1)?.split(/[?#]/)[0] ??
    "";
  const dot = last.lastIndexOf(".");
  if (dot < 0) return "other";
  const extension = last.slice(dot + 1).toLowerCase();
  if (VIDEO_EXTENSIONS.has(extension)) return "video";
  if (AUDIO_EXTENSIONS.has(extension)) return "audio";
  if (extension === "pdf") return "pdf";
  if (TEXT_EXTENSIONS.has(extension)) return "text";
  return "other";
}

export function previewsUnasked(
  kind: AttachmentKind,
  bytes: string | number | null | undefined,
): boolean {
  const cap =
    kind === "video"
      ? VIDEO_POSTER_MAX_BYTES
      : kind === "pdf"
        ? PDF_PREVIEW_MAX_BYTES
        : kind === "text"
          ? TEXT_PREVIEW_MAX_BYTES
          : 0;
  const size = Number(bytes ?? NaN);
  return cap > 0 && Number.isFinite(size) && size > 0 && size <= cap;
}
