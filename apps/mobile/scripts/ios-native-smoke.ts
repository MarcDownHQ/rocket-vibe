/** Simulator-only entry point. Production builds start at expo-router/entry. */
import 'expo-router/entry';
import { Buffer } from 'buffer';
import * as FileSystem from 'expo-file-system/legacy';
import { randomUUID } from 'expo-crypto';
import { StoreUpdates } from '../modules/app-updater/index.ts';
import { Archive } from '../modules/archive/index.ts';
import { CryptoNative } from '../modules/crypto-native/index.ts';
import { Downloads } from '../modules/downloads/index.ts';
import { ReminderAlerts } from '../modules/exact-alarms/index.ts';
import { VoiceNative } from '../modules/voice/index.ts';
import { WebCookies } from '../modules/web-cookies/index.ts';
import { WhatsApp } from '../modules/whatsapp/index.ts';

const report = FileSystem.documentDirectory + 'native-smoke.json';
const checks: string[] = [];
function check(value: unknown, name: string): asserts value {
  if (!value) throw new Error(name);
  checks.push(name);
}

async function run() {
  check(CryptoNative && Archive && WhatsApp && WebCookies && VoiceNative && Downloads && ReminderAlerts && StoreUpdates, 'registration');
  const device = randomUUID();
  const scope = { origin: 'https://crypto.example.org', instance: 'test-instance', dataEpoch: 'test-epoch', user: 'alice', device };
  const initial = await CryptoNative.open(scope);
  check(initial.phase === 'missing', 'new installation');
  const ready = await CryptoNative.initialize(initial.handle, initial.accountFingerprint);
  check(ready.phase === 'ready', 'initialization');
  await CryptoNative.close(initial.handle);
  const reopened = await CryptoNative.open(scope);
  check(reopened.phase === 'ready' && reopened.incarnation === ready.incarnation, 'keychain reopen');
  await CryptoNative.removed(reopened.handle, reopened.accountFingerprint);

  const dir = FileSystem.cacheDirectory + device + '/';
  await FileSystem.makeDirectoryAsync(dir);
  try {
    const source = dir + 'plain.txt', object = dir + 'object', plain = dir + 'reopened', zip = dir + 'notes.zip';
    await FileSystem.writeAsStringAsync(source, 'Rocket Vibe');
    const sealed = JSON.parse(await CryptoNative.sealFile(source, object));
    await CryptoNative.openFile(sealed.key, String(sealed.bytes), sealed.sha256, object, plain);
    check(await FileSystem.readAsStringAsync(plain) === 'Rocket Vibe', 'encrypted files');
    await Archive.zip(zip, [{ name: 'notes/one.txt', path: plain, compress: true, time: Date.now() }]);
    const encoded = await FileSystem.readAsStringAsync(zip, { encoding: FileSystem.EncodingType.Base64 });
    check(encoded.startsWith('UEsD'), 'archive');
    let rejected = false;
    try { await Archive.zip(zip, [{ name: '../outside', path: plain, compress: false, time: Date.now() }]); }
    catch { rejected = true; }
    check(rejected && await FileSystem.readAsStringAsync(zip, { encoding: FileSystem.EncodingType.Base64 }) === encoded, 'failed export preserves destination');

    // 100 ms of mono PCM silence at 16 kHz exercises the resampler and Opus encoder.
    const wav = Buffer.alloc(44 + 3200);
    wav.write('RIFF', 0);
    wav.writeUInt32LE(wav.length - 8, 4);
    wav.write('WAVEfmt ', 8);
    wav.writeUInt32LE(16, 16);
    wav.writeUInt16LE(1, 20);
    wav.writeUInt16LE(1, 22);
    wav.writeUInt32LE(16000, 24);
    wav.writeUInt32LE(32000, 28);
    wav.writeUInt16LE(2, 32);
    wav.writeUInt16LE(16, 34);
    wav.write('data', 36);
    wav.writeUInt32LE(3200, 40);
    await FileSystem.writeAsStringAsync(dir + 'note.wav', wav.toString('base64'), { encoding: FileSystem.EncodingType.Base64 });
    check(await WhatsApp.toVoiceNote(dir + 'note.wav', dir + 'note.ogg'), 'voice note conversion');
    const note = await FileSystem.readAsStringAsync(dir + 'note.ogg', { encoding: FileSystem.EncodingType.Base64 });
    check(Buffer.from(note, 'base64').includes(Buffer.from('OpusHead')), 'voice note codec');
  } finally { await FileSystem.deleteAsync(dir, { idempotent: true }); }

  const state = WhatsApp.newState();
  check(/^[0-9a-f]{24}$/.test(state) && !WhatsApp.running().includes(state), 'whatsapp state');
  let invalidState = false;
  try { await WhatsApp.start('../invalid'); } catch { invalidState = true; }
  check(invalidState && !WhatsApp.running().includes('../invalid'), 'whatsapp rejects invalid state');
  check((await WhatsApp.licenses())?.includes('whatsapp-rust'), 'engine notices');
  check(await WebCookies.get('https://example.org') === '' && !!(await WebCookies.userAgent()), 'web cookies');
  check(typeof Downloads.save === 'function', 'file export');
  check(typeof await ReminderAlerts.enabled() === 'boolean', 'reminder settings');
  check(StoreUpdates.version(), 'installed version');
  check(VoiceNative.snapshot().state === 'idle', 'voice state');
  check(!await VoiceNative.consumeRingNonce('0'.repeat(32)), 'unminted ring');
  check(VoiceNative.canvasRead('invalid') === null, 'canvas');
  check(!await VoiceNative.connectPcm('fixture', 'invalid', 'fixture'), 'invalid call address');
  const media = { dataChannel: 'fixture', receiveVideos: 1, videoUpFront: true, iceServers: '[]' };
  let sdp = '';
  const listener = VoiceNative.addListener('localOffer', offer => { sdp = offer.sdp; });
  try {
    check(await VoiceNative.connectExternal('fixture', 'me', 'fixture', false, true, media), 'peer connection');
    for (let i = 0; i < 40 && !sdp; i++) await new Promise(resolve => setTimeout(resolve, 50));
    check(/m=audio/.test(sdp) && /m=video/.test(sdp) && /m=application/.test(sdp), 'WebRTC media offer');
    await VoiceNative.setMicrophone(false);
    await VoiceNative.setDeafened(true);
  } finally {
    listener.remove();
    await VoiceNative.disconnect();
  }
  check(VoiceNative.snapshot().state === 'disconnected', 'teardown');
}

void run().then(
  () => FileSystem.writeAsStringAsync(report, JSON.stringify({ checks, passed: true })),
  error => FileSystem.writeAsStringAsync(report, JSON.stringify({ checks, passed: false, error: String(error) })),
);
