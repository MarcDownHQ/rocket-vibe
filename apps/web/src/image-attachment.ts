import type { FileDescriptor } from "./protocol";
import { el, button, dialog } from "./dom";
import { nt } from "./native-i18n";
import { t } from "./i18n";
import { icon, iconButton } from "./icons";

export function inlineImage(file: FileDescriptor): boolean {
  return (
    !file.encrypted &&
    file.media_type.startsWith("image/") &&
    !file.media_type.includes("svg")
  );
}
export function imageAttachment(
  file: FileDescriptor,
  load: (file: FileDescriptor, node: HTMLElement) => Promise<void>,
): HTMLElement {
  const card = el("div", "image-card");
  card.dataset.fileId = file.id;
  card.dataset.fileHash = file.sha256;
  const frame = button(
    "",
    async () => {
      await load(file, card);
      if (card.isConnected) frame.dispatchEvent(new Event("rv-image-open"));
    },
    "image-frame",
  );
  frame.setAttribute("aria-label", file.filename || nt("message.image"));
  frame.title = file.filename || "";
  if (file.filename) card.append(el("span", "attachment-title", file.filename));
  card.append(frame);
  if (Number(file.bytes) < 10 * 1024 * 1024)
    void load(file, card).catch(() => {});
  return card;
}
export interface ShownImage {
  file: Pick<FileDescriptor, "filename" | "room_id">;
  image: HTMLImageElement;
  valid: () => boolean;
}
export interface ImageSequence {
  index: number;
  count: number;
  show(index: number): Promise<ShownImage | undefined>;
}
const tiles = new WeakMap<
  HTMLElement,
  { image: HTMLImageElement; valid: () => boolean }
>();
export const galleryImage = (tile: HTMLElement) => tiles.get(tile);
export function attachImage(
  file: FileDescriptor,
  card: HTMLElement,
  url: string,
  valid: () => boolean,
): void {
  const frame = card.querySelector<HTMLElement>(".image-frame")!;
  const image = el("img", "image-attachment");
  image.alt = file.filename || "";
  if (card.classList.contains("gallery-tile")) {
    image.src = url;
    frame.append(image);
    tiles.set(card, { image, valid });
    return;
  }
  image.addEventListener("load", () => {
    const width = Math.max(120, Math.min(360, image.naturalWidth));
    const height = Math.max(
      1,
      Math.min(
        300,
        Math.round(
          (width * image.naturalHeight) / Math.max(1, image.naturalWidth),
        ),
      ),
    );
    frame.style.width = width + "px";
    frame.style.height = height + "px";
  });
  image.src = url;
  frame.append(image);
  frame.addEventListener("rv-image-open", () => {
    if (!valid()) return;
    openImage(file, image, valid);
  });
}
export function openImage(
  file: Pick<FileDescriptor, "filename" | "room_id">,
  image: HTMLImageElement,
  valid: () => boolean,
  sequence?: ImageSequence,
): void {
  let current: ShownImage = { file, image, valid };
  const [viewer, body] = dialog(file.filename || nt("message.image"));
  viewer.classList.add("image-dialog", "gtk-image-dialog");
  viewer.dataset.mediaRoom = file.room_id;
  const close = viewer.querySelector<HTMLButtonElement>(
    ".dialog-header button",
  )!;
  close.replaceChildren(icon("close"));
  close.setAttribute("aria-label", t("close"));
  const copy = el("img", "image-viewer");
  const stage = el("div", "image-stage");
  stage.append(copy);
  body.append(stage);
  const menu = el("div", "actions-menu image-actions");
  menu.popover = "auto";
  menu.setAttribute("role", "menu");
  viewer.append(menu);
  const reset = imageZoom(viewer, stage, copy, menu);
  const present = () => {
    copy.src = current.image.src;
    copy.alt = current.image.alt;
    reset();
    const title = viewer.querySelector<HTMLElement>(".dialog-header h2");
    if (title) title.textContent = current.file.filename || nt("message.image");
  };
  present();
  if (sequence && sequence.count > 1) {
    let index = sequence.index,
      request = 0;
    viewer.classList.add("image-sequence");
    const position = el("span", "image-position");
    position.setAttribute("aria-live", "polite");
    viewer.querySelector(".dialog-header")?.prepend(position);
    const step = (by: number) => {
      const target = index + by;
      if (target < 0 || target >= sequence.count) return;
      const ticket = ++request;
      void sequence
        .show(target)
        .then((next) => {
          if (ticket !== request || !next || !next.valid()) return;
          if (!viewer.isConnected || !viewer.open) return;
          index = target;
          current = next;
          present();
          sync();
        })
        .catch(() => {});
    };
    const previous = iconButton(
      "back",
      nt("viewer.previous"),
      () => step(-1),
      "flat image-step image-previous",
    );
    const next = iconButton(
      "arrow",
      nt("viewer.next"),
      () => step(1),
      "flat image-step image-next",
    );
    const sync = () => {
      position.textContent = index + 1 + " / " + sequence.count;
      const active = document.activeElement;
      previous.disabled = index === 0;
      next.disabled = index === sequence.count - 1;
      if (active?.matches(".image-step:disabled")) viewer.focus();
    };
    body.append(previous, next);
    viewer.addEventListener("keydown", (event) => {
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
        return;
      if (event.defaultPrevented || menu.matches(":popover-open")) return;
      if (event.key === "ArrowLeft") step(-1);
      else if (event.key === "ArrowRight") step(1);
      else return;
      event.preventDefault();
    });
    sync();
  }
  const live = () => current.valid() && viewer.isConnected && viewer.open;
  const png = async (): Promise<Blob> => {
    if (!live()) throw new Error("Conversation no longer available");
    await copy.decode();
    const canvas = el("canvas");
    canvas.width = copy.naturalWidth;
    canvas.height = copy.naturalHeight;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Image conversion failed");
    context.drawImage(copy, 0, 0);
    const result = await new Promise<Blob>((resolve, reject) =>
      canvas.toBlob(
        (blob) =>
          blob ? resolve(blob) : reject(new Error("Image conversion failed")),
        "image/png",
      ),
    );
    if (!live()) throw new Error("Conversation no longer available");
    return result;
  };
  const save = async () => {
    const blob = await png();
    if (!live()) return;
    const link = el("a");
    const local = URL.createObjectURL(blob);
    link.href = local;
    link.download =
      (current.file.filename || "image").trim().replace(/[\\/]/g, "_") + ".png";
    link.click();
    setTimeout(() => URL.revokeObjectURL(local), 1000);
  };
  for (const [label, action] of [
    [
      "viewer.copy",
      () =>
        navigator.clipboard.write([new ClipboardItem({ "image/png": png() })]),
    ],
    ["viewer.save", save],
    ["viewer.open", save],
  ] as const) {
    const item = button(
      nt(label),
      async () => {
        if (!live()) return;
        menu.hidePopover();
        await action();
      },
      "menu-action",
    );
    item.setAttribute("role", "menuitem");
    menu.append(item);
  }
  copy.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    menu.style.left =
      Math.max(8, Math.min(innerWidth - 258, event.clientX)) + "px";
    menu.style.top =
      Math.max(8, Math.min(innerHeight - 140, event.clientY)) + "px";
    menu.showPopover();
  });
  body.addEventListener("click", (event) => {
    if (event.target === stage || event.target === body) viewer.close();
  });
  viewer.addEventListener("close", () => {
    menu.remove();
    copy.removeAttribute("src");
  });
}

function imageZoom(
  viewer: HTMLDialogElement,
  stage: HTMLElement,
  image: HTMLImageElement,
  menu: HTMLElement,
) {
  let zoom = 1;
  const step = 1.25,
    maximum = 12;
  const controls = el("div", "image-zoom");
  const control = (label: string, text: string, action: () => void) => {
    const node = el("button", "flat", text);
    node.title = label;
    node.setAttribute("aria-label", label);
    node.addEventListener("click", action);
    controls.append(node);
    return node;
  };
  const decrease = control(nt("viewer.zoom_out"), "−", () =>
    scale(zoom / step),
  );
  const fit = control(nt("viewer.fit"), "", () => scale(1));
  const increase = control(nt("viewer.zoom_in"), "+", () => scale(zoom * step));
  viewer.append(controls);
  function scale(next: number, anchor?: MouseEvent) {
    zoom = Math.max(1, Math.min(maximum, next));
    if (!image.naturalWidth || !image.naturalHeight) return;
    const bounds = stage.getBoundingClientRect();
    const before = image.getBoundingClientRect();
    const x = anchor ? anchor.clientX - bounds.left : bounds.width / 2;
    const y = anchor ? anchor.clientY - bounds.top : bounds.height / 2;
    const factor =
      zoom *
      Math.min(
        bounds.width / image.naturalWidth,
        bounds.height / image.naturalHeight,
      );
    const width = image.naturalWidth * factor,
      height = image.naturalHeight * factor;
    image.style.width = width + "px";
    image.style.height = height + "px";
    stage.scrollTo(
      ((x + bounds.left - before.left) / before.width) * width - x,
      ((y + bounds.top - before.top) / before.height) * height - y,
    );
    fit.textContent = Number(zoom.toFixed(2)) + "×";
    const active = document.activeElement;
    decrease.disabled = fit.disabled = zoom === 1;
    increase.disabled = zoom === maximum;
    if (active?.matches(".image-zoom button:disabled")) viewer.focus();
    image.classList.toggle("zoomed", zoom > 1);
  }
  const reset = () => scale(1);
  const layout = () => scale(zoom);
  const resize = new ResizeObserver(layout);
  resize.observe(stage);
  viewer.addEventListener("close", () => resize.disconnect());
  image.addEventListener("load", layout);
  image.draggable = false;
  image.addEventListener("dblclick", (e) => scale(zoom === 1 ? 3 : 1, e));
  stage.addEventListener(
    "wheel",
    (e) => {
      if (e.ctrlKey || e.metaKey || !e.deltaY) return;
      e.preventDefault();
      scale(e.deltaY < 0 ? zoom * step : zoom / step, e);
    },
    { passive: false },
  );
  image.addEventListener("pointerdown", (e) => {
    if (zoom === 1 || e.button !== 0 || e.pointerType !== "mouse") return;
    image.setPointerCapture(e.pointerId);
  });
  image.addEventListener("pointermove", (e) => {
    if (e.pointerType === "mouse" && image.hasPointerCapture(e.pointerId))
      stage.scrollBy(-e.movementX, -e.movementY);
  });
  viewer.addEventListener("keydown", (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey || menu.matches(":popover-open"))
      return;
    if (e.key === "+" || e.key === "=") scale(zoom * step);
    else if (e.key === "-") scale(zoom / step);
    else if (e.key === "0") reset();
    else if (zoom > 1 && e.key === "ArrowLeft") stage.scrollBy(-64, 0);
    else if (zoom > 1 && e.key === "ArrowRight") stage.scrollBy(64, 0);
    else if (zoom > 1 && e.key === "ArrowUp") stage.scrollBy(0, -64);
    else if (zoom > 1 && e.key === "ArrowDown") stage.scrollBy(0, 64);
    else return;
    e.preventDefault();
  });
  return reset;
}
