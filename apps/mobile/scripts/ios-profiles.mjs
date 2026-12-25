/**
 * Installs the App Store provisioning profiles of ios/ (prebuilt with
 * RV_IOS_STORE_BUILD) from App Store Connect, and writes the export options that
 * upload the archive to TestFlight.
 *
 *   node scripts/ios-profiles.mjs <exportOptions.plist>
 *
 * API_KEY_FILE, API_KEY_ID and API_ISSUER_ID name the App Store Connect key.
 */
import { Buffer } from 'node:buffer';
import { createPrivateKey, sign } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { homedir } from 'node:os';
import path from 'node:path';

const require = createRequire(import.meta.url);
const root = path.join(import.meta.dirname, '..');
const output = process.argv[2];
const keyFile = process.env.API_KEY_FILE;
const keyId = process.env.API_KEY_ID;
const issuerId = process.env.API_ISSUER_ID;
if (!output || !keyFile || !keyId || !issuerId) {
  console.error('usage: API_KEY_FILE= API_KEY_ID= API_ISSUER_ID= node scripts/ios-profiles.mjs <exportOptions.plist>');
  process.exit(2);
}

const encode = (value) => Buffer.from(JSON.stringify(value)).toString('base64url');

function token() {
  const now = Math.floor(Date.now() / 1000);
  const body = `${encode({ alg: 'ES256', kid: keyId, typ: 'JWT' })}.${encode({
    iss: issuerId, iat: now, exp: now + 600, aud: 'appstoreconnect-v1',
  })}`;
  const key = createPrivateKey(readFileSync(keyFile));
  return `${body}.${sign('sha256', Buffer.from(body), { key, dsaEncoding: 'ieee-p1363' }).toString('base64url')}`;
}

async function profile(name) {
  const url = new URL('https://api.appstoreconnect.apple.com/v1/profiles');
  url.searchParams.set('filter[name]', name);
  const response = await fetch(url, { headers: { Authorization: `Bearer ${token()}` } });
  const body = await response.json();
  if (!response.ok) {
    throw new Error(`App Store Connect ${response.status}: ${body.errors?.map((e) => e.detail).join('; ')}`);
  }
  const found = body.data.map((entry) => entry.attributes).find((entry) => entry.name === name);
  if (!found) throw new Error(`no profile named "${name}": see docs/DEV.md, TestFlight`);
  if (found.profileState !== 'ACTIVE') throw new Error(`the profile "${name}" is ${found.profileState}: renew it`);
  return found;
}

const { signForStore } = require('../plugins/with-ios-store-signing.js').internals;
const { appleTeamId } = JSON.parse(readFileSync(path.join(root, 'app.json'), 'utf8')).expo.ios;
const project = require('xcode').project(path.join(root, 'ios/RocketVibe.xcodeproj/project.pbxproj')).parseSync();
const profiles = signForStore(project, appleTeamId);

const folder = path.join(homedir(), 'Library/Developer/Xcode/UserData/Provisioning Profiles');
mkdirSync(folder, { recursive: true });
const failures = [];
for (const name of Object.values(profiles)) {
  try {
    const { uuid, profileContent, expirationDate } = await profile(name);
    writeFileSync(path.join(folder, `${uuid}.mobileprovision`), Buffer.from(profileContent, 'base64'));
    console.log(`${name}: ${uuid}, until ${expirationDate}`);
  } catch (error) {
    failures.push(error.message);
  }
}
if (failures.length) {
  for (const failure of failures) console.error(`::error::${failure}`);
  process.exit(1);
}

const plist = require('@expo/plist').default;
writeFileSync(output, plist.build({
  method: 'app-store-connect',
  destination: 'upload',
  teamID: appleTeamId,
  signingStyle: 'manual',
  signingCertificate: 'Apple Distribution',
  provisioningProfiles: profiles,
  manageAppVersionAndBuildNumber: false,
  testFlightInternalTestingOnly: true,
  uploadSymbols: true,
}));
