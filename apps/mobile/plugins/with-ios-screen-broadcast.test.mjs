/** The extensions' targets, added to the Xcode project of Expo's own template. */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';

const require = createRequire(import.meta.url);
const { addExtension } = require('./ios-app-extension.js');
const { INFO_PLIST, entitlements } = require('./with-ios-screen-broadcast.js').internals;

function templateProject(folder) {
  const file = 'package/ios/HelloWorld.xcodeproj/project.pbxproj';
  execFileSync('tar', ['-xzf', require.resolve('expo/template.tgz'), '-C', folder, file]);
  return require('xcode').project(path.join(folder, file)).parseSync();
}

test('each extension is one target of the app, built from its sources and embedded once', () => {
  const folder = mkdtempSync(path.join(tmpdir(), 'rv-extension-'));
  try {
    const project = templateProject(folder);
    const options = { bundleId: 'com.example.app', team: 'TEAM', version: '1.2.3', build: '7' };
    addExtension(project, 'NotificationService', ['NotificationService.swift', 'SessionPush.swift'], options);
    addExtension(project, 'ScreenBroadcast', ['ScreenBroadcast.swift', 'ScreenWire.swift'], options);
    const once = project.writeSync();
    addExtension(project, 'ScreenBroadcast', ['ScreenBroadcast.swift', 'ScreenWire.swift'], options);
    assert.equal(project.writeSync(), once);

    const settings = Object.values(project.pbxXCBuildConfigurationSection())
      .map((entry) => entry.buildSettings).filter((entry) => entry?.PRODUCT_NAME === '"ScreenBroadcast"');
    assert.equal(settings.length, 2);
    for (const entry of settings) {
      assert.equal(entry.PRODUCT_BUNDLE_IDENTIFIER, '"com.example.app.ScreenBroadcast"');
      assert.equal(entry.CODE_SIGN_ENTITLEMENTS, 'ScreenBroadcast/ScreenBroadcast.entitlements');
      assert.equal(entry.DEVELOPMENT_TEAM, 'TEAM');
      assert.equal(entry.MARKETING_VERSION, '1.2.3');
    }
    for (const name of ['NotificationService', 'ScreenBroadcast']) {
      assert.equal(once.split(`/* ${name}.appex in Copy Files */ = {`).length, 2, `${name} is embedded once`);
    }
    for (const source of ['ScreenBroadcast.swift', 'ScreenWire.swift']) {
      assert.match(once, new RegExp(`/\\* "?${source}"? in Sources \\*/,`));
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test('the extension is a sample-buffer broadcast upload in the app\'s group', () => {
  assert.match(INFO_PLIST, /com\.apple\.broadcast-services-upload/);
  assert.match(INFO_PLIST, /RPBroadcastProcessModeSampleBuffer/);
  assert.match(entitlements('com.example.app'), /<string>group\.com\.example\.app<\/string>/);
});
