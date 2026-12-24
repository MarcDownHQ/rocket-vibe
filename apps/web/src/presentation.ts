import type { Message, Node as MarkdownNode, User } from "./protocol";
import { t } from "./i18n.ts";
import { nt } from "./native-i18n.ts";
/**
 * The name a person is shown by, as the timeline and the room list show it:
 * the display name, else the username (a tombstoned account has an empty
 * display name and keeps its `deleted-` username).
 */
export const personName = (user: User): string =>
  user.display_name || user.username;
export function systemText(message: Message): string {
  const value = message.system;
  if (!value) return message.text;
  return personName(message.author) + " " + systemSentence(value);
}
function systemSentence(value: NonNullable<Message["system"]>): string {
  const either = (key: string, p: string) =>
    p ? nt("sys." + key, { p }) : nt("sys." + key + "_removed");
  switch (value.kind) {
    case "call_started":
      return t("startedCall");
    case "room_created":
      return nt("sys.room_created", { p: value.name });
    case "room_renamed":
      return nt("sys.r", { p: value.name });
    case "topic_changed":
      return either("topic", value.topic);
    case "description_changed":
      return either("description", value.description);
    case "announcement_changed":
      return either("announcement", value.announcement);
    case "privacy_changed":
      return nt(value.private ? "sys.room_private" : "sys.room_public");
    case "read_only_changed":
      return nt(value.read_only ? "sys.read_only" : "sys.writable");
    case "member_joined":
      return nt("sys.uj");
    case "member_left":
      return nt("sys.ul");
    case "member_added":
      return nt("sys.au", { p: personName(value.user) });
    case "member_removed":
      return nt("sys.ru", { p: personName(value.user) });
    case "role_changed":
      return nt("sys.role_" + value.role, { p: personName(value.user) });
  }
}
function plain(nodes: MarkdownNode[]): string {
  return nodes
    .map((node) =>
      "children" in node
        ? plain(node.children)
        : "text" in node
          ? node.text
          : "name" in node
            ? (node.kind === "room_mention" ? "#" : "@") + node.name
            : node.kind === "emoji"
              ? ":" + node.shortcode + ":"
              : node.kind === "break"
                ? " "
                : "",
    )
    .join("");
}
export const previewText = (message: Message): string =>
  message.system
    ? systemText(message)
    : message.body
      ? plain(message.body.nodes)
      : message.text;
export function decorate(text: string): string | undefined {
  const match = /^\/([a-zA-Z0-9_-]+)(?:\s+([\s\S]*))?$/.exec(text.trim());
  if (!match) return text.trim().startsWith("/") ? undefined : text;
  const command = match[1],
    params = (match[2] || "").trim();
  const faces: Record<string, string> = {
    gimme: "༼ つ ◕_◕ ༽つ",
    lennyface: "( ͡° ͜ʖ ͡°)",
    shrug: "¯\\_(ツ)_/¯",
    tableflip: "(╯°□°）╯︵ ┻━┻",
    unflip: "┬─┬ ノ( ゜-゜ノ)",
  };
  if (command === "me") return params ? "_" + params + "_" : "";
  if (command === "gimme")
    return [faces[command], params].filter(Boolean).join(" ");
  if (faces[command]) return [params, faces[command]].filter(Boolean).join(" ");
  return undefined;
}
