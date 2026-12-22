import { getDocument, GlobalWorkerOptions } from "pdfjs-dist";
import worker from "pdfjs-dist/build/pdf.worker.min.mjs?url";
import { PDF_PREVIEW_MAX_BYTES } from "./attachment-kind";

GlobalWorkerOptions.workerSrc = worker;
let queue = Promise.resolve();

export function firstPage(
  blob: Blob,
  signal: AbortSignal,
): Promise<HTMLCanvasElement | null> {
  const render = async () => {
    if (signal.aborted || blob.size > PDF_PREVIEW_MAX_BYTES || !blob.size)
      return null;
    const data = await blob.arrayBuffer();
    if (signal.aborted) return null;
    const task = getDocument({
      data,
      maxImageSize: 16_000_000,
      useWasm: false,
      disableFontFace: true,
      useSystemFonts: true,
      stopAtErrors: true,
    });
    const stop = () => {
      void task.destroy().catch(() => {});
    };
    const timer = setTimeout(stop, 15000);
    signal.addEventListener("abort", stop, { once: true });
    task.onPassword = stop;
    try {
      const pdf = await task.promise;
      const page = await pdf.getPage(1);
      const natural = page.getViewport({ scale: 1 });
      const scale = 720 / Math.max(natural.width, natural.height);
      if (!Number.isFinite(scale) || scale <= 0 || signal.aborted) return null;
      const viewport = page.getViewport({ scale });
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.min(720, Math.ceil(viewport.width)));
      canvas.height = Math.max(1, Math.min(720, Math.ceil(viewport.height)));
      await page.render({ canvas, viewport }).promise;
      return signal.aborted ? null : canvas;
    } finally {
      clearTimeout(timer);
      signal.removeEventListener("abort", stop);
      await task.destroy();
    }
  };
  const result = queue.then(render);
  queue = result.then(
    () => {},
    () => {},
  );
  return result;
}
