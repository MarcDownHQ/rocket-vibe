/**
 * The iOS plugin's Podfile patch, on the Expo 57 template excerpt it targets.
 * The extension target is judged on a real `expo prebuild --platform ios`
 * (see docs/PUSH.md).
 */

import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { test } from 'node:test';

const require = createRequire(import.meta.url);
const { modularPodfile, raisedPodTargets, keychainGroup } = require('./with-ios-push.js').internals;

const TEMPLATE = `platform :ios, podfile_properties['ios.deploymentTarget'] || '16.4'

target 'rocketvibe' do
  use_expo_modules!

  config = use_native_modules!(config_command)

  post_install do |installer|
    react_native_post_install(
      installer,
      config[:reactNativePath],
    )
  end
end
`;

test('the Firebase pods switch to modular_headers, in the target, after use_expo_modules!', () => {
  const output = modularPodfile(TEMPLATE);
  assert.match(output, /use_expo_modules!\n  pod 'FirebaseCore', :modular_headers => true\n/);
  for (const pod of ['FirebaseCoreInternal', 'FirebaseMessaging', 'GoogleUtilities']) {
    assert.match(output, new RegExp(`^  pod '${pod}', :modular_headers => true$`, 'm'));
  }
});

test('replaying the patch duplicates nothing', () => {
  const one = modularPodfile(TEMPLATE);
  assert.equal(modularPodfile(one), one);
});

test('a Podfile without use_expo_modules! stops the prebuild', () => {
  assert.throws(() => modularPodfile("target 'x' do\nend\n"), /use_expo_modules!/);
});

test('every pod is raised to the minimum iOS, after React Native\'s own post_install', () => {
  const output = raisedPodTargets(TEMPLATE);
  assert.match(
    output,
    /    \)\n    # rocket-vibe: pod deployment targets\n    installer\.pods_project\.targets\.each do \|pod_target\|\n[\s\S]*?\n    end\n  end\nend\n$/,
  );
  assert.match(output, /Gem::Version\.new\(declared\) >= Gem::Version\.new\('16\.4'\)/);
  assert.match(output, /build_settings\['IPHONEOS_DEPLOYMENT_TARGET'\] = '16\.4'$/m);
  assert.equal(output.match(/post_install do/g).length, 1);
});

test('replaying the deployment target patch duplicates nothing', () => {
  const one = raisedPodTargets(TEMPLATE);
  assert.equal(raisedPodTargets(one), one);
});

test('a Podfile without post_install stops the prebuild', () => {
  assert.throws(() => raisedPodTargets("target 'x' do\nend\n"), /post_install/);
});

test('the keychain group is prefixed by the team, resolved by Xcode', () => {
  assert.equal(keychainGroup('dev.marcdown.rocketvibe'), '$(AppIdentifierPrefix)dev.marcdown.rocketvibe');
});

test('the iOS reply sends a client _id, confirms it before "not sent" and only in a room known plain', async () => {
  const { readFile } = await import('node:fs/promises');
  const swift = await readFile(new URL('../modules/notification-reply/ios/NotificationReplyAppDelegate.swift', import.meta.url), 'utf8');
  assert.match(swift, /\["_id": clientId, "rid": rid, "msg": text\]/);
  assert.match(swift, /URLQueryItem\(name: "msgId", value: clientId\)/);
  assert.match(swift, /guard roomKnownPlain\(session: session, rid: rid\) else \{\n\s+reportFailure\(content, clientId: nil, retry: false\)/);
  assert.match(swift, /info\[clientIdKey\] = clientId/);
  assert.match(swift, /"rocket-vibe-v2-" \+ digest \+ "\.db"/);
  assert.match(swift, /SELECT encrypted FROM rooms WHERE rid = \?/);
});
