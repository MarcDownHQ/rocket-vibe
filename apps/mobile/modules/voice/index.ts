import {requireNativeViewManager, requireOptionalNativeModule} from 'expo-modules-core';
import type {ComponentType} from 'react';
import type {ViewProps} from 'react-native';

import type {MediaNews} from '@rocket-vibe/provider-api/callRecord';

export type VoiceState='idle'|'connecting'|'connected'|'reconnecting'|'disconnected';
export type VoiceRoute='speaker'|'earpiece'|'bluetooth'|'wired';
export type VoiceMember={identity:string;speaking:boolean;muted:boolean;deafened:boolean;level:number;local:boolean;camera?:boolean;screen?:boolean;
  /** A native Jitsi call's display name (the room's nick); Vibez members are named by the app. */
  name?:string};
/** The process's one voice connection, as the native engine sees it. */
export type VoiceSnapshot={
  state:VoiceState;
  /** The Vibez room this connection belongs to; null once over. */
  room?:string|null;
  microphone?:boolean;
  deafened?:boolean;
  localHold?:boolean;
  /** The own camera is on; the own screen is shared. */
  camera?:boolean;
  sharing?:boolean;
  /** Whether the shared screen gave a picture yet (Android). */
  pictured?:boolean;
  /** Whether this call takes the own camera, the own screen: a native call's provider may not (a Slack huddle, a Mattermost plugin without video). */
  canCamera?:boolean;
  canScreen?:boolean;
  /** Frames are end-to-end encrypted (an encrypted room). */
  encrypted?:boolean;
  /** Why the last connection ended (LiveKit's reason, lowercase): duplicate_identity, participant_removed... */
  reason?:string|null;
  route?:VoiceRoute|null;
  routes?:VoiceRoute[];
  participants:VoiceMember[];
};
/** What an external call's offers carry besides its audio; `iceServers` is the relays to try, JSON `[{urls, username, credential}]`. */
export type ExternalMedia={replacing?:string;dataChannel:string|null;receiveVideos:number;videoUpFront:boolean;iceServers:string};
export type VoiceConnect={room:string;url:string;token:string;title:string;link?:string|null;microphone:boolean;
  /** An encrypted room's voice key, base64 (docs/protocol/VOICE.md); null in a plaintext room. */
  e2eeKey?:string|null};
type Bridge={
  snapshot():VoiceSnapshot;
  connect(options:VoiceConnect):Promise<void>;
  disconnect():Promise<void>;
  /**
   * Joins a Jitsi Meet conference natively, cameras and screens included (Rocket.Chat's Jitsi
   * provider, kChat's kMeet with its `jwt`); false when this build cannot, so the meeting's page is kept.
   */
  connectJitsi(callId:string,meeting:string,displayName:string,token:string|null,title:string):Promise<boolean>;
  /** Joins an Amazon Chime meeting natively, audio only (a Slack huddle); false when this build cannot, so the huddle's page is kept. */
  connectChime(callId:string,signalingUrl:string,audioHost:string,attendeeId:string,joinToken:string,origin:string,title:string):Promise<boolean>;
  /**
   * Joins a Mattermost Calls plugin call natively; `iceServers` is the plugin's servers as JSON,
   * `sends` what the plugin lets a member send. False when this build cannot.
   */
  connectMattermost(callId:string,server:string,token:string,channelId:string,userId:string,iceServers:string,title:string,sends:{screen:boolean;camera:boolean}):Promise<boolean>;
  /**
   * A call whose signalling the app speaks itself (Teams): each offer arrives on `localOffer`,
   * the rest goes through the `remote*` functions. `answering`: the other side offers first
   * ([`remoteOffer`]), no local offer. `video`: it takes this side's camera and screen, each
   * start or stop offered anew (streams `<identity>-camera`, `<identity>-screen`). `dataChannel`:
   * a data channel the offer opens, what arrives on it coming on `data`. `receiveVideos`: receive-only
   * video sections every offer carries, the camera taking the first. `videoUpFront`: the first offer
   * carries the camera's and the screen's sections, sending nothing yet, and a start or stop makes no new offer.
   */
  connectExternal(callId:string,identity:string,title:string,answering:boolean,video:boolean,media:ExternalMedia):Promise<boolean>;
  /** The other side refused this side's last offer: back to the last one agreed. */
  offerRejected():Promise<void>;
  /** `offerRejected`, then a new `localOffer` of what this side sends now. */
  offerAgain():Promise<void>;
  /** Whether such a call's other side can be reached, and answer: a cut connection is restarted only while it can. Android. */
  signalling?(up:boolean):Promise<void>;
  /** A `fresh` `localOffer` from a new peer connection, for a call that goes on with someone else, the running one kept until the new one connects. */
  newOffer():Promise<void>;
  /** A binary message on such a call's data channel, sent once it opens (bytes 0 to 255). */
  sendData(data:number[]):Promise<void>;
  /** Keeps this side's shared screen to what a media server takes (`ScreenWish`). */
  screenWanted?(blocks:number|null,rate:number|null,kilobits:number|null,fresh:boolean):Promise<void>;
  /**
   * A call the app's WhatsApp engine carries (its socket at `address`, `host:port#token`): its audio,
   * and its camera or screen both ways when the engine takes a video connection. False when this build cannot.
   */
  connectPcm(callId:string,address:string,title:string):Promise<boolean>;
  remoteAnswer(sdp:string):Promise<void>;
  /**
   * Answers an offer from the other side of such a call (its camera or screen, a hold): the local answer, null when it cannot.
   * A `fresh` one is answered on a new peer connection, which opens `dataChannel` when it names one, the running one kept until the new one connects.
   */
  remoteOffer(sdp:string,fresh:boolean,dataChannel:string|null):Promise<string|null>;
  remoteRoster(members:{id:string;name:string;muted:boolean}[]):Promise<void>;
  /** Every video the other side of such a call sends now, by the stream id its section carries: whose, and whether a shared screen. */
  remoteVideos(videos:{stream:string;member:string;screen:boolean}[]):Promise<void>;
  remoteEnded(reason:string):Promise<void>;
  /** A Slack canvas's `load-data` answer (base64) as JSON `{markdown, version, thread, document, title}`; null when unreadable. */
  canvasRead(load:string):string|null;
  /** The `data_binary` (base64) saving `markdown` over that answer, as JSON `{data, changed}`. */
  canvasPlan(load:string,markdown:string,session:string,suffix:string,nowSecs:number):string|null;
  /** Replaces the frame key when the room's group reaches a new epoch. */
  setE2eeKey(key:string):Promise<void>;
  setCallHeld?(callId:string,held:boolean):Promise<boolean>;
  setMicrophone(enabled:boolean):Promise<void>;
  setDeafened(on:boolean):Promise<void>;
  setRoute(route:VoiceRoute):Promise<void>;
  setCamera(enabled:boolean):Promise<void>;
  /** Requests screen sharing from the system. iOS broadcasts the whole screen from the ScreenBroadcast extension. */
  startScreenShare():Promise<boolean>;
  /** Whether the call's provider took the share, for the ongoing call's notification (Android). */
  shareTaken?(taken:boolean):Promise<void>;
  stopScreenShare():Promise<void>;
  ringback(on:boolean):Promise<void>;
  /** The hold music, looped, while nobody else is in the call. */
  holdMusic(on:boolean):Promise<void>;
  ringtone(on:boolean):Promise<void>;
  missed():Promise<void>;
  /** Stops the system ring of an incoming call the app now shows itself. */
  dismissRing(ring:string):Promise<void>;
  ringTeams?(id:string,caller:string,timeoutMs:number,declineOnly:boolean,label:string,waiting:boolean):Promise<void>;
  addListener(event:'declineTeams'|'answerWaiting',listener:(event:{id:string})=>void):{remove:()=>void};
  /** iOS: PushKit's token, which rings this device as a call. Null on a simulator. */
  voipRegistration?():Promise<{token:string;sandbox:boolean}|null>;
  /** iOS: the ring CallKit shows and nobody answered yet. */
  systemRing?():Promise<string|null>;
  /** iOS: an answered ring this app could not join; closes the system's call. */
  ringFailed?(ring:string):Promise<void>;
  /** True once for the nonce of an answer link the system ringer minted, false for any other. */
  consumeRingNonce(nonce:string):Promise<boolean>;
  /** How loud someone plays here (0 to 2) and a mute for this side only; kept for the process. */
  setPersonVolume(identity:string,volume:number,muted:boolean):Promise<void>;
  setInputVolume(volume:number):Promise<void>;
  setOutputVolume(volume:number):Promise<void>;
  /** The noise remover (RNNoise) on the microphone. */
  setNoiseSuppression(on:boolean):Promise<void>;
  /** The next screen share's lines (the screen's shorter side) and frames a second. */
  setShareQuality(height:number,fps:number):Promise<void>;
  /** Keeps a call a web page holds (Jitsi, kMeet) alive in the background, behind an ongoing call notification. */
  holdCall(title:string):Promise<void>;
  releaseCall():Promise<void>;
  /** Android: starts the `RocketVibeCall` headless task, which keeps JavaScript's timers going behind another app. */
  keepTimers?():Promise<void>;
  /** Android: the app turns with the phone (a video in full screen), else it stays upright. */
  followRotation?(on:boolean):Promise<void>;
  /** Android 14 and later can withdraw the full-screen intent: a ring is then only a notification. */
  fullScreenRings():boolean;
  openFullScreenRingSettings():Promise<void>;
  addListener(event:'change',listener:(snapshot:VoiceSnapshot)=>void):{remove:()=>void};
  /** iOS: CallKit took a ring, so the app's own prompt steps aside. */
  addListener(event:'systemRing',listener:(event:{id:string})=>void):{remove:()=>void};
  /** The held call's notification hung up. */
  addListener(event:'hangUp',listener:()=>void):{remove:()=>void};
  addListener(event:'localOffer',listener:(event:{sdp:string;restart?:boolean;fresh?:boolean})=>void):{remove:()=>void};
  /** A binary message on an external call's data channel (bytes 0 to 255). */
  addListener(event:'data',listener:(event:{data:number[]})=>void):{remove:()=>void};
  /** What an external call's media does, for its record (Android). */
  addListener(event:'media',listener:(news:MediaNews)=>void):{remove:()=>void};
  /** Someone spoke with the microphone off in a voice room (local only, nothing sent). */
  addListener(event:'mutedSpeech',listener:()=>void):{remove:()=>void};
  /** The microphone's level, 0 to 1, about ten times a second while connected. */
  addListener(event:'level',listener:(event:{level:number})=>void):{remove:()=>void};
  /** The other side of a WhatsApp call refused, or let lapse, the switch to video this side asked for: camera and screen are off. */
  addListener(event:'videoDeclined',listener:()=>void):{remove:()=>void};
  /** A native call's screen share failed before anything was sent (a Slack huddle's own session for it): the screen is off, the call goes on. */
  addListener(event:'screenUnavailable',listener:()=>void):{remove:()=>void};
  /** The screen share ended without being stopped here (Android): nothing was captured, or the system ended it. */
  addListener(event:'shareEnded',listener:(event:{why:'blank'|'ended'})=>void):{remove:()=>void};
};
/**
 * LiveKit and native provider calls. Builds without this module hide voice.
 */
export const VoiceNative=requireOptionalNativeModule<Bridge>('Voice');

export type VoiceVideoProps=ViewProps&{identity:string;source:'camera'|'screen';fit?:'cover'|'contain';
  /** Whether a picture shows, at each change. */
  onPicture?:(event:{nativeEvent:{shown:boolean}})=>void};
/** A participant's camera or screen, from the engine's room or native call. Null without the module. */
export const VoiceVideoView:ComponentType<VoiceVideoProps>|null=VoiceNative?requireNativeViewManager<VoiceVideoProps>('Voice'):null;
