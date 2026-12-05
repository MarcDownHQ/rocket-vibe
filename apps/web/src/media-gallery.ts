import type { App } from "./app";
import type { FileDescriptor, SearchPage } from "./protocol";
import { el, button, dialog, toast } from "./dom";
import { t, language } from "./i18n";
import { nt } from "./native-i18n";
import { icon, iconButton } from "./icons";
import { humanSize } from "./media-format";
import { videoAttachment, badge } from "./video-attachment";
import {
  fetchRoomFiles,
  mergeFiles,
  isMedia,
  type RoomFile,
} from "./room-files";

type Tab = "media" | "files";

export function mediaGallery(
  app: App,
  room: string,
): HTMLDialogElement | undefined {
  if (!app.model.rooms.has(room)) return;
  const fence = app.roomFence(room);
  const encrypted = !!app.model.rooms.get(room)?.encrypted;
  const [node, body] = dialog(t("mediaAndFiles"));
  node.classList.add("media-gallery-dialog");
  node.dataset.mediaRoom = room;
  const active = () => node.open && fence();
  const privateChat = () =>
    encrypted && app.privateChat?.room === room && app.privateChat.active
      ? app.privateChat
      : undefined;
  const load = async (file: FileDescriptor, target: HTMLElement) => {
    if (!active()) return;
    const chat = privateChat();
    if (chat) return chat.actions.file(file, target);
    if (encrypted) throw new Error(t("encryptedHint"));
    return app.file(file, target);
  };
  const tabs = el("div", "tabs media-gallery-tabs"),
    grid = el("div", "media-gallery-grid"),
    list = el("div", "media-gallery-files"),
    status = el("div", "media-gallery-status");
  tabs.setAttribute("role", "tablist");
  body.append(tabs, grid, list, status);
  let tab: Tab = "media",
    files: RoomFile[] = [],
    next: string | null | undefined,
    loading = false,
    failed = false;
  const cells = new Map<string, HTMLElement>();
  const visible = new IntersectionObserver(
    (entries) => {
      for (const entry of entries)
        if (entry.isIntersecting) {
          visible.unobserve(entry.target);
          const file = files.find(
            (item) =>
              item.id === (entry.target as HTMLElement).dataset.galleryFile,
          );
          if (file)
            void load(file.source, entry.target as HTMLElement).catch(() => {});
        }
    },
    { root: body, rootMargin: "200px" },
  );
  const children: HTMLDialogElement[] = [];
  const date = (ts: number) =>
    new Date(ts).toLocaleDateString(language, {
      day: "numeric",
      month: "short",
      year: "numeric",
    });
  const openVideo = (file: RoomFile) => {
    if (!active()) return;
    const [child, content] = dialog(file.name);
    child.classList.add("media-gallery-video-dialog");
    child.dataset.mediaRoom = room;
    children.push(child);
    const card = videoAttachment(file.source, load);
    content.append(card);
    card.querySelector<HTMLButtonElement>(".video-play-trigger")?.click();
  };
  const mediaCell = (file: RoomFile) => {
    if (file.kind === "image") {
      const card = el("div", "image-card media-gallery-cell");
      card.dataset.galleryFile = file.id;
      const frame = button(
        "",
        async () => {
          await load(file.source, card);
          if (card.isConnected) frame.dispatchEvent(new Event("rv-image-open"));
        },
        "image-frame",
      );
      frame.setAttribute("aria-label", file.name);
      frame.title = file.name;
      card.append(frame);
      visible.observe(card);
      return card;
    }
    const cell = button("", () => openVideo(file), "media-gallery-cell");
    cell.classList.add("media-gallery-video");
    cell.dataset.galleryFile = file.id;
    cell.title = file.name;
    cell.setAttribute("aria-label", file.name);
    cell.append(badge());
    return cell;
  };
  const fileRow = (file: RoomFile) => {
    const row = el("div", "file-card media-gallery-file");
    row.dataset.galleryFile = file.id;
    const top = el("div", "file-top"),
      symbol = el("span", "file-icon"),
      names = el("div", "file-names");
    symbol.append(icon(file.kind === "audio" ? "audio-file" : "text-file"));
    names.append(
      el("div", "file-title", file.name),
      el(
        "div",
        "file-detail",
        [file.size === null ? "" : humanSize(file.size), file.mime]
          .filter(Boolean)
          .join(" · "),
      ),
      el("div", "media-gallery-meta dim", file.author + " · " + date(file.ts)),
    );
    const download = async () => {
      await load(file.source, row);
      if (active())
        row.querySelector<HTMLAnchorElement>("a.file-download")?.click();
    };
    top.append(
      symbol,
      names,
      iconButton("download", t("download"), download, "file-download-trigger"),
      file.kind === "audio"
        ? button(
            nt("file.play"),
            async () => {
              await load(file.source, row);
              if (active())
                await row.querySelector<HTMLMediaElement>("audio")?.play();
            },
            "file-play-trigger file-action",
          )
        : button(nt("file.open"), download, "file-action"),
    );
    row.append(top);
    return row;
  };
  const cell = (file: RoomFile) => {
    let value = cells.get(file.id);
    if (!value) {
      value = isMedia(file) ? mediaCell(file) : fileRow(file);
      cells.set(file.id, value);
    }
    return value;
  };
  const paint = () => {
    grid.hidden = tab !== "media";
    list.hidden = tab !== "files";
    const shown = files.filter((file) => isMedia(file) === (tab === "media"));
    const target = tab === "media" ? grid : list;
    for (const file of shown)
      if (!cells.get(file.id)?.isConnected) target.append(cell(file));
    status.replaceChildren();
    if (failed) {
      status.append(
        el("p", "dim", t("mediaFailed")),
        button(t("retry"), () => more(), "media-gallery-retry"),
      );
    } else if (loading) status.append(el("p", "dim", t("loading")));
    else if (next === null && !shown.length)
      status.append(
        el(
          "p",
          "dim media-gallery-empty",
          t(tab === "media" ? "noMedia" : "noFiles"),
        ),
      );
  };
  const more = async (): Promise<void> => {
    if (loading || next === null || !active()) return;
    loading = true;
    failed = false;
    paint();
    try {
      const page = await fetchRoomFiles(room, next ?? null, {
        encrypted,
        listing: !!app.info?.capabilities.room_files,
        request: (path) => app.api.request<SearchPage>(path),
        local: () =>
          encrypted
            ? (privateChat()?.messages() ?? [])
            : app.model.messages.values(),
      });
      if (!active()) return;
      files = mergeFiles(files, page.files);
      next = page.next;
    } catch {
      if (!active()) return;
      failed = true;
    } finally {
      loading = false;
    }
    paint();
    if (active() && next && body.scrollHeight <= body.clientHeight)
      await more();
  };
  body.addEventListener("scroll", () => {
    if (body.scrollHeight - body.scrollTop - body.clientHeight < 160)
      void more().catch(toast);
  });
  const tabButton = (label: string, value: Tab) => {
    const control = button(label, () => {
      tab = value;
      for (const other of tabs.children)
        other.setAttribute("aria-selected", String(other === control));
      paint();
      if (next && body.scrollHeight <= body.clientHeight) return more();
    });
    control.setAttribute("role", "tab");
    control.setAttribute("aria-selected", String(value === tab));
    control.dataset.galleryTab = value;
    return control;
  };
  tabs.append(
    tabButton(t("mediaTab"), "media"),
    tabButton(t("filesTab"), "files"),
  );
  node.addEventListener(
    "close",
    () => {
      visible.disconnect();
      for (const child of children) if (child.open) child.close();
    },
    { once: true },
  );
  void more().catch(toast);
  return node;
}
