import { createRoot } from "react-dom/client";
import { AppContext } from "../src/ui/context";
import { MessageView } from "../src/ui/messages";
import { webActions } from "../src/translations";
import { objectURL } from "../src/object-urls";
import "../src/extra.css";

const files = ["small", "oversize", "unknown", "locked", "unreadable"].map(
  (id, i) => ({
    id,
    sha256: id,
    filename: id + ".pdf",
    media_type: "application/pdf",
    encrypted: id === "locked",
    bytes: ["500", "10485761", null, "500", "13"][i],
  }),
);
window.downloads = [];
const actions = {
  async file(file, node) {
    window.downloads.push(file.id);
    const link = document.createElement("a");
    link.className = "file-download";
    link.href = objectURL(
      new Blob([file.id === "small" ? window.fixture : "invalid"], {
        type: "application/pdf",
      }),
    );
    node.append(link);
  },
  async previewImage(message, image, target) {
    const img = document.createElement("img");
    img.alt = image.sha256;
    img.src = "data:image/gif;base64,R0lGODlhAQABAAD/ACwAAAAAAQABAAACADs=";
    target.append(img);
  },
};
const message = {
  id: "example",
  room_id: "room",
  created_at: "2026-01-01T10:00:00Z",
  author: { id: "alice", username: "alice" },
  files,
  text: "https://x.com/old/status/123 https://twitter.com/old/status/123 https://x.com/second/status/456",
  previews: [
    {
      url: "https://twitter.com/old/status/123",
      title: "Example Author (@new) on X",
      description: "A local preview",
      image: { bytes: "100", sha256: "picture" },
    },
  ],
};
const room = { id: message.room_id, encrypted: false };
const app = {
  model: { rooms: new Map([[room.id, room]]) },
  personal: webActions(),
};
createRoot(document.getElementById("root")).render(
  <AppContext.Provider value={app}>
    <MessageView grouped message={message} mine="me" actions={actions} />
  </AppContext.Provider>,
);
