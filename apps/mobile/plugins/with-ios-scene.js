/* global __dirname */
const { withAppDelegate, withInfoPlist } = require('expo/config-plugins');
const fs = require('node:fs');
const path = require('node:path');

const delegate = 'RocketVibeSceneDelegate';

function sceneAppDelegate(source) {
  if (source.includes(`class ${delegate}:`)) return source;
  const startup = /    window = UIWindow\(frame: UIScreen\.main\.bounds\)\n    factory\.startReactNative\([\s\S]*?launchOptions: launchOptions\)/;
  if (!startup.test(source) || !source.includes('var window: UIWindow?')) {
    throw new Error('with-ios-scene: unexpected Expo AppDelegate window setup');
  }
  const scene = fs.readFileSync(path.join(__dirname, 'ios-scene.swift'), 'utf8');
  return source
    .replace('var window: UIWindow?', 'var window: UIWindow?\n  var initialOptions: [UIApplication.LaunchOptionsKey: Any]?')
    .replace(startup, '    initialOptions = launchOptions') + '\n' + scene;
}

module.exports = function withIosScene(config) {
  withInfoPlist(config, mod => {
    mod.modResults.UIApplicationSceneManifest = {
      UIApplicationSupportsMultipleScenes: false,
      UISceneConfigurations: {
        UIWindowSceneSessionRoleApplication: [{
          UISceneConfigurationName: 'Default',
          UISceneDelegateClassName: delegate,
        }],
      },
    };
    return mod;
  });
  return withAppDelegate(config, mod => {
    mod.modResults.contents = sceneAppDelegate(mod.modResults.contents);
    return mod;
  });
};
