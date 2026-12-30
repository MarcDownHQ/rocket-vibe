/** Store signing, on the Xcode project of Expo's own template with an extension added. */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';

const require = createRequire(import.meta.url);
const { addExtension } = require('./ios-app-extension.js');
const withIosStoreSigning = require('./with-ios-store-signing.js');
const { signForStore } = withIosStoreSigning.internals;

function templateProject(folder) {
  const file = 'package/ios/HelloWorld.xcodeproj/project.pbxproj';
  execFileSync('tar', ['-xzf', require.resolve('expo/template.tgz'), '-C', folder, file]);
  return require('xcode').project(path.join(folder, file)).parseSync();
}

function withBuild(build, run) {
  const before = process.env.RV_IOS_STORE_BUILD;
  if (build === undefined) delete process.env.RV_IOS_STORE_BUILD;
  else process.env.RV_IOS_STORE_BUILD = build;
  try {
    return run();
  } finally {
    if (before === undefined) delete process.env.RV_IOS_STORE_BUILD;
    else process.env.RV_IOS_STORE_BUILD = before;
  }
}

test('each target of the Release configuration gets its own profile, Debug keeps its signing', () => {
  const folder = mkdtempSync(path.join(tmpdir(), 'rv-store-'));
  try {
    const project = templateProject(folder);
    const options = { bundleId: 'com.example.app', team: 'TEAM', version: '1.2.3', build: '7' };
    addExtension(project, 'ScreenBroadcast', ['ScreenBroadcast.swift'], options);
    const profiles = signForStore(project, 'TEAM');
    assert.equal(profiles['com.example.app.ScreenBroadcast'], 'RocketVibe App Store ScreenBroadcast');
    assert.equal(Object.keys(profiles).length, 2);

    const named = Object.values(project.pbxXCBuildConfigurationSection())
      .filter((entry) => entry.buildSettings?.PRODUCT_NAME);
    assert.equal(named.length, 4);
    for (const { name, buildSettings } of named) {
      const release = name === 'Release';
      assert.equal(buildSettings.CODE_SIGN_STYLE === 'Manual', release);
      assert.equal(buildSettings.CODE_SIGN_IDENTITY === '"Apple Distribution"', release);
      assert.equal('PROVISIONING_PROFILE_SPECIFIER' in buildSettings, release);
    }
    assert.doesNotThrow(() => project.writeSync());
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test('nothing changes without a build number, and a wrong one is refused', () => {
  const config = () => ({ name: 'x', slug: 'x', ios: { appleTeamId: 'TEAM' } });
  assert.deepEqual(withBuild(undefined, () => withIosStoreSigning(config())), config());
  assert.throws(() => withBuild('12-beta', () => withIosStoreSigning(config())), /not a build number/);
  assert.throws(() => withBuild('12', () => withIosStoreSigning({ name: 'x', slug: 'x' })), /appleTeamId/);
  assert.equal(withBuild('12.1', () => withIosStoreSigning(config())).ios.buildNumber, '12.1');
});

test('app.json lists the plugin first, so that it runs after every extension is added', () => {
  const { expo } = JSON.parse(readFileSync(new URL('../app.json', import.meta.url), 'utf8'));
  assert.equal(expo.plugins[0], './plugins/with-ios-store-signing');
});
