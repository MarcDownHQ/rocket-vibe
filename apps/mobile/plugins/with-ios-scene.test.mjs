import assert from 'node:assert/strict';
import { test } from 'node:test';
import withIosScene from './with-ios-scene.js';

const template = `class AppDelegate: ExpoAppDelegate {
  var window: UIWindow?
  func application() {
    reactNativeFactory = factory
    window = UIWindow(frame: UIScreen.main.bounds)
    factory.startReactNative(
      withModuleName: "main",
      in: window,
      launchOptions: launchOptions)
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }
}`;

async function apply(mod, modResults) {
  const config = withIosScene({ name: 'test', slug: 'test' });
  const result = await config.mods.ios[mod]({ ...config, modRequest: {}, modResults });
  return result.modResults;
}

test('the scene manifest selects the generated single-window delegate', async () => {
  const { UIApplicationSceneManifest: manifest, UIBackgroundModes } =
    await apply('infoPlist', { UIBackgroundModes: ['audio'] });
  assert.deepEqual(UIBackgroundModes, ['audio']);
  assert.equal(manifest.UIApplicationSupportsMultipleScenes, false);
  const roles = manifest.UISceneConfigurations.UIWindowSceneSessionRoleApplication;
  assert.equal(roles.length, 1);
  const { contents } = await apply('appDelegate', { contents: template });
  assert.ok(contents.includes(`@objc(${roles[0].UISceneDelegateClassName})`));
  assert.doesNotMatch(contents, /UIWindow\(frame:/);
  assert.match(contents, /UIWindow\(windowScene: scene\)/);
  assert.equal(contents.match(/factory\.startReactNative\(/g).length, 1);
  assert.ok(contents.indexOf('factory.startReactNative(') > contents.indexOf('willConnectTo'));
  assert.equal((await apply('appDelegate', { contents })).contents, contents);
});

test('unexpected Expo window templates fail prebuild', async () => {
  await assert.rejects(apply('appDelegate', { contents: 'class AppDelegate {}' }), /unexpected Expo/);
});
