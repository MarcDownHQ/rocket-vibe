const { withEntitlementsPlist, withXcodeProject } = require('expo/config-plugins');

/**
 * RV_IOS_STORE_BUILD, the build number, turns the prebuild into one for App
 * Store Connect: every target is signed with the team's distribution certificate
 * and its own named profile (scripts/ios-profiles.mjs installs them). Without
 * it, Xcode keeps its automatic development signing.
 *
 * FIRST in app.json's plugins: Expo runs the Xcode project changes from the last
 * plugin to the first, and this one needs every extension's target to exist.
 */
const IDENTITY = 'Apple Distribution';

function profileName(target) {
  return `RocketVibe App Store ${target}`;
}

function unquoted(value) {
  return String(value ?? '').replace(/^"|"$/g, '');
}

/** The profile of each target in the project, by bundle identifier. */
function signForStore(project, team) {
  const lists = project.pbxXCConfigurationList();
  const configurations = project.pbxXCBuildConfigurationSection();
  const profiles = {};
  for (const target of Object.values(project.pbxNativeTargetSection())) {
    if (typeof target !== 'object') continue;
    const name = unquoted(target.name);
    for (const { value } of lists[target.buildConfigurationList].buildConfigurations) {
      if (unquoted(configurations[value].name) !== 'Release') continue;
      const settings = configurations[value].buildSettings;
      delete settings['"CODE_SIGN_IDENTITY[sdk=iphoneos*]"'];
      Object.assign(settings, {
        CODE_SIGN_STYLE: 'Manual',
        CODE_SIGN_IDENTITY: `"${IDENTITY}"`,
        DEVELOPMENT_TEAM: team,
        PROVISIONING_PROFILE_SPECIFIER: `"${profileName(name)}"`,
      });
      profiles[unquoted(settings.PRODUCT_BUNDLE_IDENTIFIER)] = profileName(name);
    }
  }
  return profiles;
}

function withIosStoreSigning(config) {
  const build = process.env.RV_IOS_STORE_BUILD;
  if (!build) return config;
  if (!/^\d+(\.\d+){0,2}$/.test(build)) {
    throw new Error(`with-ios-store-signing: RV_IOS_STORE_BUILD "${build}" is not a build number`);
  }
  const team = config.ios?.appleTeamId;
  if (!team) throw new Error('with-ios-store-signing: ios.appleTeamId missing from app.json');
  config.ios.buildNumber = build;

  config = withEntitlementsPlist(config, (config) => {
    config.modResults['aps-environment'] = 'production';
    return config;
  });
  return withXcodeProject(config, (config) => {
    signForStore(config.modResults, team);
    return config;
  });
}

module.exports = withIosStoreSigning;
module.exports.internals = { profileName, signForStore };
