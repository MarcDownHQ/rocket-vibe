// rv-core/content.rs human_size, including its fixed (non-localized) units.
export function humanSize(bytes: string | number): string {
  let value = Number(bytes);
  if (value < 1024) return value + " B";
  const units = ["KB", "MB", "GB", "TB"];
  value /= 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return value.toFixed(value < 10 ? 1 : 0) + " " + units[unit];
}

const SERVABLE_TYPES = new Set([
  "application/octet-stream",
  "text/plain",
  "application/pdf",
  "application/zip",
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
  "audio/mpeg",
  "audio/ogg",
  "audio/wav",
  "audio/mp4",
  "audio/webm",
  "video/mp4",
  "video/quicktime",
  "video/webm",
]);

// apps/server/src/files.rs allowed()
export function servableType(mime: string): string {
  return SERVABLE_TYPES.has(mime) ? mime : "application/octet-stream";
}
