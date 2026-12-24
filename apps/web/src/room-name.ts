import type { Room, User } from "./protocol";
import { personName } from "./presentation.ts";

/**
 * What a room is called on screen: a direct message carries the other
 * person's name, as in the desktop app. The server names the room after both
 * people, so without the live peer the reader's own half is dropped.
 */
export function roomName(
  room: Pick<Room, "kind" | "name">,
  me?: User,
  peer?: User | null,
): string {
  if (room.kind !== "direct") return room.name;
  if (peer) return personName(peer);
  const halves = room.name.split(" / ");
  if (halves.length !== 2 || !me) return room.name;
  const own = halves.findIndex(
    (half) => half === me.display_name || half === me.username,
  );
  return own < 0 ? room.name : halves[1 - own];
}
