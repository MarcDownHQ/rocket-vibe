/**
 * The message kinds beside text: recordings, contacts, locations, polls, Loop
 * components, Skype's media. One the apps cannot draw says what it is, as an
 * event after its author's name, instead of leaving no trace. Mirrors
 * `rv-teams/src/kinds.rs`.
 */

import { cardActivity } from './cards.ts';
import { decodeEntities } from './entities.ts';
import { attribute, elementEnd, tags, type Tag } from './html.ts';
import { objectView, uriObject } from './media.ts';
import { fileAttachments, htmlToMarkdown, isGraphShare, isOneOnOne, str } from './translate.ts';

type Doc = Record<string, unknown>;

export const UNSUPPORTED = 'rv-unsupported';
export const UNSUPPORTED_CARD = 'rv-unsupported-card';

/** What a message shows: its text and what its properties carry (`body`), this
 *  text and these attachments, a sentence after its author's name with its
 *  parameter, or nothing, as in Teams. */
export type Content =
  | { shows: 'body' }
  | { shows: 'read'; text: string; attachments: Doc[] }
  | { shows: 'event'; type: string; param: string | null }
  | { shows: 'nothing' };

const BODY: Content = { shows: 'body' };
const NOTHING: Content = { shows: 'nothing' };
export const event = (type: string, param: string | null = null): Content => ({ shows: 'event', type, param });
export const row = (text: string, attachments: Doc[]): Content => ({ shows: 'read', text, attachments });

/** The kind of a message, `RichText/` aside and in lower case; null for one
 *  that is no message (a thread event, a control or an unknown family). */
function family(kind: string): string | null {
  const lower = kind.toLowerCase();
  if (lower.startsWith('richtext')) return lower.slice('richtext'.length).replace(/^\/+/, '');
  return ['text', 'collaborate', 'embed', 'poll', 'smartcard'].includes(lower) ? lower : null;
}

/** The kinds Teams keeps in a conversation and draws nowhere: a meeting's ids
 *  and the call history's own rows. */
const undrawn = (kind: string) => kind === 'media_meetingobjects' || kind.startsWith('media_calllog');

/** Whether a kind never makes a row, so that it cannot be read past either. */
export function neverShown(kind: string): boolean {
  return kind.startsWith('ThreadActivity/') || kind.startsWith('Control/') || undrawn(family(kind) ?? '');
}

export function readKind(conversation: string, raw: unknown): Content {
  const kind = str(raw, 'messagetype') ?? '', content = str(raw, 'content') ?? '';
  const known = family(kind);
  switch (known) {
    case null: return fileAttachments(raw) !== null ? BODY : NOTHING;
    case '': case 'html': case 'text': case 'collaborate': case 'embed': case 'files': return BODY;
    case 'sms': return row(content.trimStart().startsWith('<') ? htmlToMarkdown(content) : content.trim(), []);
    case 'media_card': {
      const read = cardActivity(content);
      return read !== null && (read.text !== '' || read.cards.length > 0) ? row(read.text, read.cards) : event(UNSUPPORTED_CARD);
    }
    case 'media_callrecording': case 'media_localrecording': return recording(conversation, content, known);
    case 'media_calltranscript': return isOneOnOne(conversation) ? event('rv-transcript') : NOTHING;
    case 'contacts': return event('rv-shared-contact', contacts(content));
    case 'location': return event('rv-shared-location', location(content));
    case 'poll': return event('rv-unsupported-poll');
    case 'scheduledcallinvite': return event('rv-unsupported-call');
    default: {
      if (undrawn(known)) return NOTHING;
      const shown = uriObject(content);
      if (shown !== null) return row('', [shown]);
      if (fileAttachments(raw) !== null) return BODY;
      return event(UNSUPPORTED, (kind.split('/').pop() ?? kind).replace(/^Media_/, ''));
    }
  }
}

function element(content: string, name: string): Tag | null {
  return tags(content).find((tag) => !tag.closing && tag.name === name) ?? null;
}

function value(tag: Tag | null, name: string): string | null {
  const read = tag === null ? '' : decodeEntities(attribute(tag.text, name) ?? '').trim();
  return read === '' ? null : read;
}

/** Who a recording's row is about: the one who stopped it, else who started it. */
export function recorder(raw: unknown): string | null {
  if (!['media_callrecording', 'media_localrecording'].includes(family(str(raw, 'messagetype') ?? '') ?? '')) return null;
  const content = str(raw, 'content') ?? '';
  const person = (name: string) => {
    const mri = value(element(content, name), 'value');
    return mri?.includes(':') ? mri : null;
  };
  const stopped = value(element(content, 'recordingstatus'), 'code') === '202';
  return (stopped ? person('recordingterminatorid') : null) ?? person('recordinginitiatorid');
}

/** A recording's message: its file once it is saved where Graph reads it, else
 *  the state it tells (`RecordingStatus`: 0 started, 202 stopped, 200 saved,
 *  anything else failed). One of a transcript alone shows in a one-to-one chat
 *  only, and one without `contentTypes` nowhere, as in Teams. */
function recording(conversation: string, content: string, kind: string): Content {
  const items = tags(content).filter((tag) => !tag.closing && tag.name === 'item');
  const item = (type: string) => value(items.find((tag) => value(tag, 'type')?.toLowerCase() === type) ?? null, 'uri');
  const shared = item('onedriveforbusinessvideo');
  if (shared !== null && isGraphShare(shared)) return row('', [{ title: recordingTitle(content, shared), title_link: shared, type: 'file' }]);
  const stored = item('amsvideo');
  const url = stored === null ? null : `${stored.replace(/\/+$/, '')}/views/video`;
  if (url !== null && objectView(url) !== null) return row('', [{ video_url: url, title: recordingTitle(content, '') }]);
  const holds = value(element(content, 'recordingcontent'), 'contentTypes');
  if (holds === 'Transcript') return isOneOnOne(conversation) ? event('rv-transcript') : NOTHING;
  if (holds === null && kind === 'media_callrecording') return NOTHING;
  const state = element(content, 'recordingstatus');
  const code = value(state, 'code') ?? '', status = value(state, 'status') ?? '';
  const by = status === '' ? ({ '0': 'Initial', '202': 'ChunkFinished', '200': 'Saved' } as Record<string, string>)[code] ?? '' : status;
  switch (by) {
    case 'Initial': return event('rv-recording-started');
    case 'ChunkFinished': case 'ExportRetryStarted': return event('rv-recording-stopped');
    case 'Success': return event(kind === 'media_localrecording' ? 'rv-recording-stopped' : 'rv-recording-saved');
    case 'Saved': case 'ExportRetrySuccess': return event('rv-recording-saved');
    default: return event('rv-recording-failed');
  }
}

/** A recording's name: its file's, else the meeting's title. */
function recordingTitle(content: string, url: string): string {
  const named = value(element(content, 'originalname'), 'v');
  if (named !== null) return named;
  let file = url.split(/[?#]/)[0]?.split('/').pop() ?? '';
  try { file = decodeURIComponent(file); } catch { /* kept as sent */ }
  if (file.includes('.') && !file.endsWith('.aspx')) return file;
  const tag = element(content, 'title');
  const title = tag === null ? '' : decodeEntities(content.slice(tag.end, elementEnd(content, tag)[0])).trim();
  return title === '' ? 'recording.mp4' : `${title}.mp4`;
}

/** The people a contact card names: `<c s="<skype id>" f="<name>"/>` each. */
function contacts(content: string): string | null {
  const names = tags(content)
    .filter((tag) => !tag.closing && tag.name !== 'contacts')
    .map((tag) => value(tag, 'f') ?? value(tag, 's'))
    .filter((name): name is string => name !== null);
  return names.length > 0 ? names.join(', ') : null;
}

/** A location's address, else its coordinates, which Skype writes in degrees
 *  or in millionths of a degree. */
function location(content: string): string | null {
  const tag = element(content, 'location');
  const degrees = (name: string, most: number): string | null => {
    const read = Number(value(tag, name) ?? NaN);
    const at = Math.abs(read) > most ? read / 1e6 : read;
    return Math.abs(at) <= most ? at.toFixed(5) : null;
  };
  const address = value(tag, 'address');
  if (address !== null) return address;
  const latitude = degrees('latitude', 90), longitude = degrees('longitude', 180);
  return latitude !== null && longitude !== null ? `${latitude}, ${longitude}` : null;
}
