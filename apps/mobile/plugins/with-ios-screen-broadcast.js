/* global __dirname */
const { withDangerousMod, withXcodeProject } = require('expo/config-plugins');
const fs = require('node:fs');
const path = require('node:path');
const { addExtension, targetOptions } = require('./ios-app-extension');

/**
 * The broadcast upload extension that carries the whole screen, other apps
 * included, to the call in the app. They meet in the app group expo-share-intent
 * already gives the app, over the socket of modules/voice/ios/ScreenWire.swift.
 */
const TARGET = 'ScreenBroadcast';
const SOURCES = [
  path.join(__dirname, 'ios-screen-broadcast', `${TARGET}.swift`),
  path.join(__dirname, '..', 'modules', 'voice', 'ios', 'ScreenWire.swift'),
];

const HEADER = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>`;

const INFO_PLIST = `${HEADER}
  <key>CFBundleDevelopmentRegion</key>
  <string>$(DEVELOPMENT_LANGUAGE)</string>
  <key>CFBundleDisplayName</key>
  <string>RocketVibe</string>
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
    <string>com.apple.broadcast-services-upload</string>
    <key>NSExtensionPrincipalClass</key>
    <string>$(PRODUCT_MODULE_NAME).${TARGET}</string>
    <key>RPBroadcastProcessMode</key>
    <string>RPBroadcastProcessModeSampleBuffer</string>
  </dict>
</dict>
</plist>
`;

function entitlements(bundleId) {
  return `${HEADER}
  <key>com.apple.security.application-groups</key>
  <array>
    <string>group.${bundleId}</string>
  </array>
</dict>
</plist>
`;
}

function bundleIdOf(config) {
  const bundleId = config.ios?.bundleIdentifier;
  if (!bundleId) throw new Error('with-ios-screen-broadcast: ios.bundleIdentifier missing from app.json');
  return bundleId;
}

function withIosScreenBroadcast(config) {
  config = withDangerousMod(config, [
    'ios',
    async (config) => {
      const folder = path.join(config.modRequest.platformProjectRoot, TARGET);
      fs.mkdirSync(folder, { recursive: true });
      for (const source of SOURCES) fs.copyFileSync(source, path.join(folder, path.basename(source)));
      fs.writeFileSync(path.join(folder, `${TARGET}-Info.plist`), INFO_PLIST);
      fs.writeFileSync(path.join(folder, `${TARGET}.entitlements`), entitlements(bundleIdOf(config)));
      return config;
    },
  ]);
  return withXcodeProject(config, (config) => {
    const sources = SOURCES.map((source) => path.basename(source));
    addExtension(config.modResults, TARGET, sources, targetOptions(config, bundleIdOf(config)));
    return config;
  });
}

module.exports = withIosScreenBroadcast;
module.exports.internals = { INFO_PLIST, entitlements };
