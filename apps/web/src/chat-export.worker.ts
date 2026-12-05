/// <reference lib="webworker" />
import { Zip } from "./zip";

declare const self: DedicatedWorkerGlobalScope;

export type ZipRequest =
  { type: "add"; name: string; data: Blob; when: number } | { type: "finish" };
export type ZipAnswer =
  { type: "zip"; blob: Blob } | { type: "error"; message: string };

const zip = new Zip();
let queue: Promise<void> = Promise.resolve();
self.onmessage = (event: MessageEvent<ZipRequest>) => {
  const request = event.data;
  queue = queue
    .then(async () => {
      if (request.type === "add")
        await zip.add(request.name, request.data, new Date(request.when));
      else self.postMessage({ type: "zip", blob: zip.finish() } as ZipAnswer);
    })
    .catch((error: unknown) => {
      self.postMessage({
        type: "error",
        message: error instanceof Error ? error.message : String(error),
      } as ZipAnswer);
    });
};
