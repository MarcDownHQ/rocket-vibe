import searchIcon from "./icons-native/system-search-symbolic.svg";
import addIcon from "./icons-native/list-add-symbolic.svg";
import attachIcon from "./icons-native/mail-attachment-symbolic.svg";
import micIcon from "./icons-native/audio-input-microphone-symbolic.svg";
import smileIcon from "./icons-native/face-smile-symbolic.svg";
import logoutIcon from "./icons-native/system-log-out-symbolic.svg";
import pinIcon from "./icons-native/view-pin-symbolic.svg";
import backIcon from "./icons-native/go-previous-symbolic.svg";
import closeIcon from "./icons-native/window-close-symbolic.svg";
import videoIcon from "./icons-native/camera-video-symbolic.svg";
import profileIcon from "./icons-native/avatar-default-symbolic.svg";
import notificationsIcon from "./icons-native/preferences-system-notifications-symbolic.svg";
import languageIcon from "./icons-native/preferences-desktop-locale-symbolic.svg";
import securityIcon from "./icons-native/security-high-symbolic.svg";
import devicesIcon from "./icons-native/computer-symbolic.svg";
import appIcon from "./icons-native/emblem-system-symbolic.svg";
import adminIcon from "./icons-native/network-server-symbolic.svg";
import usersIcon from "./icons-native/system-users-symbolic.svg";
import arrowIcon from "./icons-native/go-next-symbolic.svg";
import imageIcon from "./icons-native/image-x-generic-symbolic.svg";
import editIcon from "./icons-native/document-edit-symbolic.svg";
import copyIcon from "./icons-native/edit-copy-symbolic.svg";
import refreshIcon from "./icons-native/view-refresh-symbolic.svg";
import playIcon from "./icons-native/media-playback-start-symbolic.svg";
import pauseIcon from "./icons-native/media-playback-pause-symbolic.svg";
import volumeIcon from "./icons-native/audio-volume-high-symbolic.svg";
import headphonesIcon from "./icons-native/audio-headphones-symbolic.svg";
import screenIcon from "./icons-native/video-display-symbolic.svg";
import leaveIcon from "./icons-native/call-stop-symbolic.svg";
import callIcon from "./icons-native/call-start-symbolic.svg";
import downloadIcon from "./icons-native/folder-download-symbolic.svg";
import moderationIcon from "./icons-native/dialog-warning-symbolic.svg";
import roomsIcon from "./icons-native/chat-message-new-symbolic.svg";
import botsIcon from "./icons-native/system-run-symbolic.svg";
import workflowsIcon from "./icons-native/media-playlist-repeat-symbolic.svg";
import upIcon from "./icons-native/go-up-symbolic.svg";
import downIcon from "./icons-native/go-down-symbolic.svg";
import trashIcon from "./icons-native/user-trash-symbolic.svg";
import panUpIcon from "./icons-native/pan-up-symbolic.svg";
import micMutedIcon from "./icons-native/microphone-disabled-symbolic.svg";
import volumeMutedIcon from "./icons-native/audio-volume-muted-symbolic.svg";
import cameraWebIcon from "./icons-native/camera-web-symbolic.svg";
import volumeLowIcon from "./icons-native/audio-volume-low-symbolic.svg";
import fullscreenIcon from "./icons-native/view-fullscreen-symbolic.svg";
import restoreIcon from "./icons-native/view-restore-symbolic.svg";
import openFileIcon from "./icons-native/document-open-symbolic.svg";
import stopIcon from "./icons-native/media-playback-stop-symbolic.svg";
import lockIcon from "./icons-native/channel-secure-symbolic.svg";
import audioFileIcon from "./icons-native/audio-x-generic-symbolic.svg";
import textFileIcon from "./icons-native/text-x-generic-symbolic.svg";
import moreIcon from "./icons-native/view-more-horizontal-symbolic.svg";
import moreVerticalIcon from "./icons-native/view-more-symbolic.svg";
import bulletsIcon from "./icons-native/view-list-bullet-symbolic.svg";
import numbersIcon from "./icons-native/view-list-ordered-symbolic.svg";
import checkIcon from "./icons-native/object-select-symbolic.svg";
import starIcon from "./icons-native/starred-symbolic.svg";
import unstarIcon from "./icons-native/non-starred-symbolic.svg";
import alarmIcon from "./icons-native/alarm-symbolic.svg";
import newMessageIcon from "./icons-native/mail-message-new-symbolic.svg";
import latestIcon from "./icons-native/go-bottom-symbolic.svg";
import panDownIcon from "./icons-native/pan-down-symbolic.svg";
import panEndIcon from "./icons-native/pan-end-symbolic.svg";
import saveIcon from "./icons-native/document-save-symbolic.svg";
import documentFileIcon from "./icons-native/x-office-document-symbolic.svg";
import videoFileIcon from "./icons-native/video-x-generic-symbolic.svg";
import mutedIcon from "./icons-native/notifications-disabled-symbolic.svg";
import { button } from "./dom";

const native = {
  more: moreIcon,
  "more-vertical": moreVerticalIcon,
  bullets: bulletsIcon,
  numbers: numbersIcon,
  check: checkIcon,
  star: starIcon,
  unstar: unstarIcon,
  alarm: alarmIcon,
  "new-message": newMessageIcon,
  latest: latestIcon,
  "section-open": panDownIcon,
  "section-closed": panEndIcon,
  save: saveIcon,
  unfollow: mutedIcon,
  lock: lockIcon,
  "audio-file": audioFileIcon,
  "text-file": textFileIcon,
  "document-file": documentFileIcon,
  "video-file": videoFileIcon,
  fullscreen: fullscreenIcon,
  restore: restoreIcon,
  "open-file": openFileIcon,
  stop: stopIcon,
  camera: cameraWebIcon,
  "volume-low": volumeLowIcon,
  "audio-menu": panUpIcon,
  "mic-muted": micMutedIcon,
  "volume-muted": volumeMutedIcon,
  bots: botsIcon,
  workflows: workflowsIcon,
  up: upIcon,
  down: downIcon,
  trash: trashIcon,
  headphones: headphonesIcon,
  screen: screenIcon,
  "leave-call": leaveIcon,
  call: callIcon,
  download: downloadIcon,
  moderation: moderationIcon,
  rooms: roomsIcon,
  // The desktop's thread-list button uses the same symbol.
  threads: roomsIcon,
  notes: textFileIcon,
  follow: notificationsIcon,
  play: playIcon,
  pause: pauseIcon,
  volume: volumeIcon,
  profile: profileIcon,
  notifications: notificationsIcon,
  language: languageIcon,
  security: securityIcon,
  devices: devicesIcon,
  app: appIcon,
  admin: adminIcon,
  users: usersIcon,
  arrow: arrowIcon,
  image: imageIcon,
  edit: editIcon,
  copy: copyIcon,
  refresh: refreshIcon,
  search: searchIcon,
  plus: addIcon,
  attach: attachIcon,
  mic: micIcon,
  smile: smileIcon,
  settings: appIcon,
  logout: logoutIcon,
  pin: pinIcon,
  back: backIcon,
  close: closeIcon,
  video: videoIcon,
};

type Drawing = {
  box: string;
  path: string;
  width: number;
  transform?: string;
};
// GTK draws these two itself (widgets.rs): the theme has neither.
const drawn = {
  send: {
    box: "0 0 20 20",
    path: "M10 16.5v-13M4.5 9 10 3.5 15.5 9",
    width: 2.4,
  },
  link: {
    box: "-8 -8 16 16",
    path: "M-4.8-2.6h3.2a2.6 2.6 0 0 1 0 5.2h-3.2a2.6 2.6 0 0 1 0-5.2ZM1.6-2.6h3.2a2.6 2.6 0 0 1 0 5.2h-3.2a2.6 2.6 0 0 1 0-5.2Z",
    width: 1.8,
    transform: "rotate(-45)",
  },
} satisfies Record<string, Drawing>;

export type IconName = keyof typeof native | keyof typeof drawn;

export function iconSource(name: IconName): {
  mask?: string;
  drawing?: Drawing;
} {
  return name in drawn
    ? { drawing: drawn[name as keyof typeof drawn] }
    : { mask: native[name as keyof typeof native] };
}

export function icon(name: IconName): SVGSVGElement | HTMLSpanElement {
  const { mask, drawing } = iconSource(name);
  if (!drawing) {
    const node = document.createElement("span");
    node.className = "symbolic-icon";
    node.style.maskImage = "url(" + JSON.stringify(mask) + ")";
    node.setAttribute("aria-hidden", "true");
    return node;
  }
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", drawing.box);
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(svg.namespaceURI, "path");
  for (const [key, value] of Object.entries({
    d: drawing.path,
    transform: drawing.transform,
    fill: "none",
    stroke: "currentColor",
    "stroke-width": String(drawing.width),
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
  }))
    if (value) path.setAttribute(key, value);
  svg.append(path);
  return svg;
}

export function iconButton(
  name: IconName,
  label: string,
  action: () => void | Promise<void>,
  className = "flat",
): HTMLButtonElement {
  const node = button("", action, className);
  node.title = label;
  node.setAttribute("aria-label", label);
  node.append(icon(name));
  return node;
}
