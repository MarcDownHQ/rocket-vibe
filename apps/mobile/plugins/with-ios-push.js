/* global __dirname */
const {
  withDangerousMod,
  withEntitlementsPlist,
  withInfoPlist,
  withPodfile,
  withXcodeProject,
} = require('expo/config-plugins');
const fs = require('fs');
const path = require('path');
const { IOS_MIN_TARGET, addExtension, targetOptions } = require('./ios-app-extension');

/**
 * iOS push, through FCM like Android (see docs/PUSH.md, "iOS"):
 *
 * - `FirebaseAppDelegateProxyEnabled = false`: Firebase does not swizzle the
 *   AppDelegate, which expo-notifications already handles; modules/fcm-token
 *   hands it the APNs token by hand;
 * - the Firebase pods with `modular_headers`: the fcm-token Swift module imports
 *   FirebaseMessaging, and FirebaseCoreInternal (Swift) depends on
 *   GoogleUtilities, which defines no module without it;
 * - the Notification Service Extension (ios-notification-service/), target
 *   `NotificationService`, which fetches the content through `push.get`;
 * - a keychain group shared by the app and the extension, FIRST in the app's
 *   list: it is the default group expo-secure-store writes to, hence where the
 *   extension reads the session;
 * - every pod raised to the app's minimum iOS: Xcode 27 refuses to build a
 *   target below iOS 15, and Firebase's PromisesObjC (9.0), nanopb,
 *   GoogleUtilities and GoogleDataTransport (12.0) declare less.
 */

const TARGET = 'NotificationService';
const SOURCE_SWIFT = path.join(__dirname, 'ios-notification-service', `${TARGET}.swift`);
// Session and language read from the keychain: same source as the notification
// reply (modules/notification-reply), compiled into both targets.
const SOURCE_SESSION = path.join(__dirname, '..', 'modules', 'notification-reply', 'ios', 'SessionPush.swift');

const MODULAR_PODS = [
  'FirebaseCore',
  'FirebaseCoreInternal',
  'FirebaseCoreExtension',
  'FirebaseInstallations',
  'FirebaseMessaging',
  'GoogleDataTransport',
  'GoogleUtilities',
  'nanopb',
];

function keychainGroup(bundleId) {
  return `$(AppIdentifierPrefix)${bundleId}`;
}

function modularPodfile(podfile) {
  if (podfile.includes("pod 'FirebaseMessaging', :modular_headers => true")) return podfile;
  const anchor = /^(\s*)use_expo_modules!.*$/m;
  const found = podfile.match(anchor);
  if (!found) throw new Error('with-ios-push: use_expo_modules! not found in the Podfile');
  const inset = found[1];
  const rows = MODULAR_PODS.map((pod) => `${inset}pod '${pod}', :modular_headers => true`).join('\n');
  return podfile.replace(anchor, (row) => `${row}\n${rows}`);
}

const POD_TARGETS_MARKER = '# rocket-vibe: pod deployment targets';

function raisedPodTargets(podfile) {
  if (podfile.includes(POD_TARGETS_MARKER)) return podfile;
  const block = /^(\s*)post_install do \|installer\|\n[\s\S]*?\n\1end$/m;
  const found = podfile.match(block);
  if (!found) throw new Error('with-ios-push: post_install not found in the Podfile');
  const inset = `${found[1]}  `;
  const rows = [
    POD_TARGETS_MARKER,
    'installer.pods_project.targets.each do |pod_target|',
    '  pod_target.build_configurations.each do |build_configuration|',
    "    declared = build_configuration.build_settings['IPHONEOS_DEPLOYMENT_TARGET']",
    `    next if declared && Gem::Version.new(declared) >= Gem::Version.new('${IOS_MIN_TARGET}')`,
    `    build_configuration.build_settings['IPHONEOS_DEPLOYMENT_TARGET'] = '${IOS_MIN_TARGET}'`,
    '  end',
    'end',
  ].map((row) => `${inset}${row}`).join('\n');
  return podfile.replace(block, (whole) => whole.replace(/\n(\s*)end$/, `\n${rows}\n$1end`));
}

function extensionEntitlements(group) {
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>keychain-access-groups</key>
  <array>
    <string>${group}</string>
  </array>
</dict>
</plist>
`;
}

const INFO_PLIST_EXTENSION = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>$(DEVELOPMENT_LANGUAGE)</string>
  <key>CFBundleDisplayName</key>
  <string>${TARGET}</string>
  <key>CFBundleExecutable</key>
  <string>$(EXECUTABLE_NAME)</string>
  <key>CFBundleIdentifier</key>
  <string>$(PRODUCT_BUNDLE_IDENTIFIER)</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>$(PRODUCT_NAME)</string>
  <key>CFBundlePackageType</key>
  <string>$(PRODUCT_BUNDLE_PACKAGE_TYPE)</string>
  <key>CFBundleShortVersionString</key>
  <string>$(MARKETING_VERSION)</string>
  <key>CFBundleVersion</key>
  <string>$(CURRENT_PROJECT_VERSION)</string>
  <key>NSExtension</key>
  <dict>
    <key>NSExtensionPointIdentifier</key>
    <string>com.apple.usernotifications.service</string>
    <key>NSExtensionPrincipalClass</key>
    <string>$(PRODUCT_MODULE_NAME).${TARGET}</string>
  </dict>
</dict>
</plist>
`;

function bundleIdOf(config) {
  const bundleId = config.ios?.bundleIdentifier;
  if (!bundleId) throw new Error('with-ios-push: ios.bundleIdentifier missing from app.json');
  return bundleId;
}

function withIosPush(config) {
  config = withInfoPlist(config, (config) => {
    config.modResults.FirebaseAppDelegateProxyEnabled = false;
    return config;
  });

  config = withEntitlementsPlist(config, (config) => {
    const group = keychainGroup(bundleIdOf(config));
    const existing = config.modResults['keychain-access-groups'] ?? [];
    config.modResults['keychain-access-groups'] = [group, ...existing.filter((g) => g !== group)];
    // A call push breaks through a Focus (NotificationService.swift).
    config.modResults['com.apple.developer.usernotifications.time-sensitive'] = true;
    return config;
  });

  config = withPodfile(config, (config) => {
    config.modResults.contents = raisedPodTargets(modularPodfile(config.modResults.contents));
    return config;
  });

  config = withDangerousMod(config, [
    'ios',
    async (config) => {
      const folder = path.join(config.modRequest.platformProjectRoot, TARGET);
      fs.mkdirSync(folder, { recursive: true });
      fs.copyFileSync(SOURCE_SWIFT, path.join(folder, `${TARGET}.swift`));
      fs.copyFileSync(SOURCE_SESSION, path.join(folder, 'SessionPush.swift'));
      fs.writeFileSync(path.join(folder, `${TARGET}-Info.plist`), INFO_PLIST_EXTENSION);
      fs.writeFileSync(
        path.join(folder, `${TARGET}.entitlements`),
        extensionEntitlements(keychainGroup(bundleIdOf(config))),
      );
      return config;
    },
  ]);

  return withXcodeProject(config, (config) => {
    const options = targetOptions(config, bundleIdOf(config));
    addExtension(config.modResults, TARGET, [`${TARGET}.swift`, 'SessionPush.swift'], options);
    return config;
  });
}

module.exports = withIosPush;
module.exports.internals = { modularPodfile, raisedPodTargets, keychainGroup };
