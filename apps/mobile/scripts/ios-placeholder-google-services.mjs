// Prints a GoogleService-Info.plist for builds that have no Firebase project at
// hand (CI, the simulator). FirebaseApp.configure() raises on a malformed app id
// or API key, so the values are well-formed; push cannot work with them.
//
//   node scripts/ios-placeholder-google-services.mjs > GoogleService-Info.plist
import {readFileSync} from 'node:fs';

const {expo} = JSON.parse(readFileSync(new URL('../app.json', import.meta.url), 'utf8'));
const sender = '0'.repeat(12);
const entries = {
  API_KEY: 'AIza' + '0'.repeat(35),
  GCM_SENDER_ID: sender,
  PLIST_VERSION: '1',
  BUNDLE_ID: expo.ios.bundleIdentifier,
  PROJECT_ID: 'rocket-vibe-placeholder',
  STORAGE_BUCKET: 'rocket-vibe-placeholder.appspot.com',
  IS_ADS_ENABLED: false,
  IS_ANALYTICS_ENABLED: false,
  IS_APPINVITE_ENABLED: false,
  IS_GCM_ENABLED: true,
  IS_SIGNIN_ENABLED: false,
  GOOGLE_APP_ID: `1:${sender}:ios:${'0'.repeat(16)}`,
};

const rows = Object.entries(entries).map(([key, value]) => {
  const node = typeof value === 'boolean' ? `<${value}/>` : `<string>${value}</string>`;
  return `  <key>${key}</key>\n  ${node}`;
});

process.stdout.write(`<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
${rows.join('\n')}
</dict>
</plist>
`);
