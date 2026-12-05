import type { App } from "./app";
import type { Message } from "./protocol";
import { segment } from "./api";
import { el, button, dialog, confirmationDialog, toast } from "./dom";
import { t, language } from "./i18n";
import {
  exportName,
  fromMessage,
  roomHistory,
  writeExport,
  type ExportFile,
  type ExportMessage,
  type ExportProgress,
  type ExportReason,
} from "./chat-export";
import type { ZipAnswer, ZipRequest } from "./chat-export.worker";

export function saveFile(blob: Blob, name: string): void {
  const url = URL.createObjectURL(blob);
  const link = el("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}

export function exportChat(
  app: App,
  room: string,
): HTMLDialogElement | undefined {
  if (!app.model.rooms.has(room)) return;
  const fence = app.roomFence(room);
  const [node, responses] = confirmationDialog(
    t("exportChat"),
    t("exportChatChoice"),
  );
  node.classList.add("chat-export-dialog");
  node.dataset.exportRoom = room;
  const start = (media: boolean) => {
    node.close();
    if (fence()) runExport(app, room, media);
  };
  responses.append(
    button(t("cancel"), () => node.close(), "flat confirmation-cancel"),
    button(
      t("exportWithoutMedia"),
      () => start(false),
      "flat confirmation-action chat-export-text",
    ),
    button(
      t("exportWithMedia"),
      () => start(true),
      "flat confirmation-action chat-export-media",
    ),
  );
  return node;
}

function merged(
  plain: readonly ExportMessage[],
  clear: readonly ExportMessage[],
): ExportMessage[] {
  const out: ExportMessage[] = [];
  let i = 0,
    j = 0;
  while (i < plain.length || j < clear.length)
    out.push(
      j >= clear.length || (i < plain.length && plain[i].ts <= clear[j].ts)
        ? plain[i++]
        : clear[j++],
    );
  return out;
}

class Packer {
  private worker = new Worker(
    new URL("./chat-export.worker.ts", import.meta.url),
    { type: "module" },
  );
  private failure?: string;
  private waiting?: (answer: ZipAnswer) => void;
  constructor() {
    this.worker.onmessage = (event: MessageEvent<ZipAnswer>) => {
      if (event.data.type === "error") this.failure = event.data.message;
      this.waiting?.(event.data);
    };
    this.worker.onerror = () => {
      this.failure = "zip_failed";
      this.waiting?.({ type: "error", message: this.failure });
    };
  }
  add(name: string, data: Blob, when: number): void {
    if (this.failure) throw new Error(this.failure);
    this.worker.postMessage({ type: "add", name, data, when } as ZipRequest);
  }
  finish(): Promise<Blob> {
    return new Promise((resolve, reject) => {
      if (this.failure) return reject(new Error(this.failure));
      this.waiting = (answer) =>
        answer.type === "zip"
          ? resolve(answer.blob)
          : reject(new Error(answer.message));
      this.worker.postMessage({ type: "finish" } as ZipRequest);
    });
  }
  stop(): void {
    this.worker.terminate();
  }
}

function runExport(app: App, room: string, media: boolean): void {
  const title = app.model.rooms.get(room)?.name || room;
  const encrypted = !!app.model.rooms.get(room)?.encrypted;
  const fence = app.roomFence(room);
  const [node, body] = dialog(t("exportChat"));
  node.classList.add("chat-export-progress");
  node.dataset.exportRoom = room;
  const controller = new AbortController(),
    signal = controller.signal;
  node.addEventListener("close", () => controller.abort(), { once: true });
  const phase = el("p", "chat-export-phase", t("exportReading")),
    count = el("p", "chat-export-count"),
    oldest = el("p", "dim chat-export-oldest"),
    actions = el("div", "chat-export-actions");
  actions.append(
    button(t("cancel"), () => node.close(), "flat chat-export-cancel"),
  );
  body.append(phase, count, oldest, actions);
  const live = () => {
    if (!fence()) node.close();
    return !signal.aborted;
  };
  const show = (state: ExportProgress) => {
    if (!live()) return;
    count.textContent = t("exportCount").replace(
      "{count}",
      state.messages.toLocaleString(language),
    );
    oldest.textContent = state.oldest
      ? t("exportOldest").replace(
          "{date}",
          new Date(state.oldest).toLocaleDateString(language, {
            day: "numeric",
            month: "short",
            year: "numeric",
          }),
        )
      : "";
  };
  let packer: Packer | undefined;
  let closeCrypto: (() => Promise<void>) | undefined;
  const work = async () => {
    const source = {
      request: <T>(path: string) => app.api.request<T>(path),
      signal,
      progress: show,
    };
    const history = await roomHistory(room, source);
    const reasons: ExportReason[] = [];
    if (!history.complete) reasons.push("failed");
    let messages = history.messages.map(fromMessage);
    let fetch = (file: ExportFile) =>
      app.api.blob("/api/v1/files/" + segment(file.source.id));
    if (encrypted) {
      const { encryptedHistory } = await import("./crypto/export");
      const clear = await encryptedHistory(
        app,
        room,
        history.messages as readonly Message[],
        signal,
        show,
      );
      closeCrypto = clear.close;
      if (!clear.complete && !reasons.includes("failed"))
        reasons.push("failed");
      if (clear.startMissing) reasons.push("encrypted_start");
      messages = merged(messages, clear.messages);
      fetch = (file) => clear.file(file.source);
    }
    if (!live()) return;
    const files = media
      ? messages.reduce((total, message) => total + message.files.length, 0)
      : 0;
    let done = 0;
    if (media) packer = new Packer();
    const progressMedia = () => {
      phase.textContent = t("exportMedia")
        .replace("{done}", String(done))
        .replace("{total}", String(files));
    };
    if (media) progressMedia();
    const { text, missing } = await writeExport(
      messages,
      media
        ? async (file, name) => {
            try {
              const blob = await fetch(file);
              if (!live()) throw signal.reason;
              packer!.add(name, blob, Date.now());
              return true;
            } catch (error) {
              if (signal.aborted) throw error;
              return false;
            } finally {
              done++;
              if (live()) progressMedia();
            }
          }
        : null,
      () => !live(),
    );
    if (!live()) return;
    if (missing) reasons.push("missing_media");
    phase.textContent = t("exportPacking");
    const textBlob = new Blob([text], { type: "text/plain;charset=utf-8" });
    let output = textBlob;
    if (packer) {
      packer.add(exportName(title, false, false), textBlob, Date.now());
      output = await packer.finish();
    }
    if (!live()) return;
    if (!reasons.length) {
      saveFile(output, exportName(title, media, false));
      node.close();
      return;
    }
    phase.textContent = t("exportIncomplete");
    phase.classList.add("chat-export-incomplete");
    const why = el("div", "chat-export-reasons");
    for (const reason of reasons)
      why.append(
        el(
          "p",
          "dim",
          reason === "failed"
            ? t("exportFailed")
            : reason === "encrypted_start"
              ? t("exportEncryptedStart")
              : t("exportMissingMedia").replace("{count}", String(missing)),
        ),
      );
    oldest.after(why);
    actions.replaceChildren(
      button(
        t("exportDiscard"),
        () => node.close(),
        "flat chat-export-discard",
      ),
      button(
        t("exportKeepPartial"),
        () => {
          saveFile(output, exportName(title, media, true));
          node.close();
        },
        "flat chat-export-keep",
      ),
    );
  };
  void work()
    .catch((error) => {
      if (signal.aborted) return;
      node.close();
      toast(error);
    })
    .finally(() => {
      packer?.stop();
      void closeCrypto?.().catch(() => {});
    });
}
