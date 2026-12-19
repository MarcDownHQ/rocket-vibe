const blobs = new Map<string, Blob>();

export function objectURL(blob: Blob): string {
  const url = URL.createObjectURL(blob);
  blobs.set(url, blob);
  return url;
}
export function revokeObjectURL(url: string): void {
  blobs.delete(url);
  URL.revokeObjectURL(url);
}
export const objectBlob = (url: string): Blob | undefined => blobs.get(url);
