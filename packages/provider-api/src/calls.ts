import type { MediaNews } from './callRecord.ts';

export type CallScope={room?:string;membership?:string|null;alive?:()=>boolean};

/** An Amazon Chime attendee's credentials, for a call the voice engine carries itself. */
export type ChimeCredentials={signalingUrl:string;audioHost:string;attendeeId:string;joinToken:string;origin:string};

/** The voice engine, for a call whose audio another part of the app carries as raw PCM (WhatsApp). */
export type PcmCallEngine={
  /** Opens the session on the audio socket at `address` (`host:port#token`). */
  connect:(address:string)=>Promise<void>;
  roster:(members:{id:string;name:string;muted:boolean}[])=>Promise<void>;
  ended:(reason:string)=>Promise<void>;
  /** Resolves when the call is hung up here. */
  left:()=>Promise<void>;
  /** Tells each change of the microphone, on or off; returns its unsubscribe. */
  microphone:(listener:(on:boolean)=>void)=>()=>void;
};

/** What the voice engine needs to join a Mattermost Calls plugin call itself. */
export type MattermostCallCredentials={server:string;token:string;channelId:string;userId:string;iceServers:{urls:string[];username:string;credential:string}[];
  /** What the plugin lets a member send besides the microphone (`/config` `AllowScreenSharing`, `EnableVideo`). */
  screen:boolean;camera:boolean};

/** The voice engine, for a call whose signalling the provider speaks itself. */
/** A TURN relay the media may go through (`iceServers` of a peer connection). */
export type IceServer={urls:string[];username:string;credential:string};

/** What a call fails with when this side left before the provider took it. */
export const CALL_LEFT='call_left';
export const leftHere=(error:unknown):boolean=>error instanceof Error&&error.message===CALL_LEFT;

export type CallProgress='ringing'|'forwarded'|'voicemail';
/** Why a provider ends this side's share: refused, the call held, or someone else's took its place. */
export type ShareEnd={why:'refused'|'held'}|{why:'taken';name:string|null};
/** What a media server takes of this side's shared screen: squares of 16 pixels a side in a picture, pictures a second, kilobits a second (null: no ceiling, 0 in one of them: a pause), and whether a complete picture is to go at once. */
export type ScreenWish={blocks:number|null;rate:number|null;bits:number|null;fresh:boolean};
export type HoldAction='hold'|'resume'|'back';
export type HoldState={
  phase:'live'|'holding'|'held'|'resuming'|'holdFailed'|'resumeFailed'|'replaced';
  since:number|null;
  shareEnded:boolean;
  canHold:boolean;
};
export type TransferAction={kind:'choose'|'cancel'}|{kind:'send';target:string};
export type TransferState=
  |{phase:'available'|'preparing'|'choosing';peer:string}
  |{phase:'waiting'|'calling'|'failed'|'transferred'|'unknown';peer:string;target:string};
export type TransferControl={
  show:(state:TransferState|null)=>void;
  listen:(action:(request:TransferAction)=>void)=>()=>void;
};
export type HoldControl={
  transfer?:TransferControl;
  /** Resolves only after this call's media has stopped or been restored. Holding cancels pending shares too. */
  setHeld:(held:boolean)=>Promise<boolean>;
  show:(state:HoldState|null)=>void;
  listen:(action:(request:HoldAction)=>void)=>()=>void;
};
export type ExternalCallEngine={
  localHold?:HoldControl;
  progress?:(status:CallProgress|null)=>void;
  lastParticipant?:(alone:boolean)=>void;
  remoteHold?:(name:string|null)=>void;
  /**
   * Opens the session under this identity; `dataChannel` names a data channel the offer opens, `receiveVideos` the receive-only video sections it carries (the camera taking the first).
   * With `videoUpFront` the first offer carries the camera's and the screen's sections, sending nothing yet, and a start or stop makes no new offer.
   */
  start:(identity:string,options?:{dataChannel?:string;receiveVideos?:number;videoUpFront?:boolean;iceServers?:IceServer[]})=>Promise<void>;
  /** The local offer, once its candidates are gathered. */
  offer:()=>Promise<string>;
  answer:(sdp:string)=>Promise<void>;
  /** Whether the provider took this side's share: until then it is only starting. */
  shareAccepted?:(accepted:boolean)=>void;
  /** Ends this side's share, for a reason to say. */
  shareEnded?:(why:ShareEnd)=>Promise<void>;
  /** The other side refused this side's last offer: back to what was negotiated before it. */
  offerRejected?:()=>Promise<void>;
  /** `offerRejected`, then a new offer of what this side sends now. */
  offerAgain?:()=>Promise<void>;
  /** Whether the other side can be reached, and answer: the engine restarts a cut connection only while it can. */
  signalling?:(up:boolean)=>Promise<void>;
  /** An offer of a new peer connection, for a call that goes on with someone else, the running one kept until the new one connects; null when it cannot. */
  newOffer?:()=>Promise<string|null>;
  /** Whether this side's microphone is on, as the call screen asked. */
  microphone?:()=>boolean;
  setMicrophone?:(on:boolean)=>Promise<void>;
  /** Tells each change of `microphone`; returns its unsubscribe. */
  spoken?:(listener:()=>void)=>()=>void;
  /**
   * Answers an offer from the other side (a hold, a resume); null when it cannot.
   * A `fresh` one is answered on a new peer connection, which opens `dataChannel` when it names one, the running one kept until the new one connects.
   */
  answerOffer?:(sdp:string,renewal?:{fresh:boolean;dataChannel:string|null})=>Promise<string|null>;
  roster:(members:{id:string;name:string;muted:boolean;held?:boolean}[])=>Promise<void>;
  /** The call ended elsewhere, for this reason. */
  ended:(reason:string)=>Promise<void>;
  /** Resolves when the call is over here, with the engine's reason: `client_initiated` when hung up. */
  left:()=>Promise<string|null|void>;
  /** What the call's media does, for its record; returns its unsubscribe. */
  media?:(listener:(news:MediaNews)=>void)=>()=>void;
  /**
   * This side's later offers, made when its camera or screen starts or stops; returns its unsubscribe.
   * `restart` restarts the connection's ICE, the connection lost or cut too long; `fresh` comes from a new peer connection taking the call over.
   */
  offers?:(listener:(sdp:string,made?:{restart:boolean;fresh:boolean})=>void)=>()=>void;
  /** What this side sends now, as the call screen asked. */
  sending?:()=>{camera:boolean;screen:boolean};
  /** Tells each change of what this side's video sections send, their track on; returns its unsubscribe. */
  sent?:(listener:(now:{camera:boolean;screen:boolean})=>void)=>()=>void;
  /** Every video the other side sends now, by the stream id its section carries: whose, and whether a shared screen. */
  videos?:(videos:{stream:string;member:string;screen:boolean}[])=>Promise<void>;
  /** Keeps this side's shared screen to what the media server takes. */
  screenWanted?:(wish:ScreenWish)=>Promise<void>;
  /** A binary message on the data channel `start` opened, sent once it is open. */
  sendData?:(data:Uint8Array)=>Promise<void>;
  /** What arrives on that data channel; returns its unsubscribe. */
  data?:(listener:(data:Uint8Array)=>void)=>()=>void;
};

export type NativeCalls={
  available:(room?:string,membership?:string|null)=>Promise<boolean>;
  memo:()=>boolean;
  callMembers?:(room:string)=>Promise<{jid:string;name:string}[]>;
  start:(room:string,membership:string|null|undefined,alive:()=>boolean,members?:string[])=>Promise<string>;
  join:(id:string,scope:CallScope,alive:()=>boolean,state?:{cam?:boolean;mic?:boolean})=>Promise<string>;
  decline?:(id:string)=>Promise<void>;
  finish?:(id:string,connected:boolean)=>Promise<void>;
  /** A call the voice engine can carry over Amazon Chime: joins it and answers its credentials (Slack's huddles). */
  chime?:(id:string)=>Promise<ChimeCredentials>;
  /** A Mattermost Calls plugin call the voice engine joins itself: what it needs. */
  mattermost?:(id:string)=>Promise<MattermostCallCredentials>;
  /** Whether this room's call can run on the voice engine with `placeExternal`. */
  placeable?:(room:string)=>boolean;
  /** Whether any call of this room, started or joined, is its own one `placeExternal` joins (a Teams channel's or meeting's). */
  joinsInRoom?:(room:string)=>boolean;
  /** Places this room's call on the engine, or with `join` joins the one running there (a call card's Join): resolves once the provider took it. */
  placeExternal?:(room:string,engine:ExternalCallEngine,join?:boolean)=>Promise<void>;
  /** Whether the call ringing in this room can be answered on the voice engine. */
  answerable?:(room:string)=>boolean;
  /** Answers the call ringing in this room on the engine: resolves once accepted. */
  answerExternal?:(room:string,engine:ExternalCallEngine)=>Promise<void>;
  /** Carries this call (a ringing one by id, or `wa:<jid>` to call someone) with its audio on `engine`: resolves once its audio runs. */
  carryPcm?:(id:string,engine:PcmCallEngine)=>Promise<void>;
  /** The name of someone in such a call, from the id the call gives them. */
  personName?:(identity:string)=>Promise<string|null>;
};

/** How long a call the server rang (Teams) rings when nothing says it stopped. */
export const SERVER_RING_MS = 60_000;

export type CallSignal =
  | { kind: 'call'; rid: string; messageId: string; callId: string; authorId: string; ts: number }
  | { kind: 'over'; messageId: string }
  /** A call the server rang this app with itself (Teams): no message to check. */
  | { kind: 'ring'; rid: string; messageId: string; callId: string; callerId: string; callerName: string | null; group?: boolean; declineOnly?: boolean }
  /** The call the server rang stopped ringing here (Teams: answered elsewhere or over): the one `messageId` names, else whichever rings. */
  | { kind: 'rung-over'; messageId?: string };

/** The server's record of a call. */
export type CallCheck = { rid: string; callerId: string; callerName: string | null; over: boolean; joined: readonly string[] };
