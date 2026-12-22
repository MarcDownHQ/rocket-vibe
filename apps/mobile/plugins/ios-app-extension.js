const IOS_MIN_TARGET = '16.4';

function iosMinTarget(project) {
  const configurations = project.pbxXCBuildConfigurationSection();
  for (const key of Object.keys(configurations)) {
    const settings = configurations[key]?.buildSettings;
    if (settings?.IPHONEOS_DEPLOYMENT_TARGET) return settings.IPHONEOS_DEPLOYMENT_TARGET;
  }
  return IOS_MIN_TARGET;
}

/** Adds an app extension built from `sources`, with `<name>-Info.plist` and `<name>.entitlements` beside them. */
function addExtension(project, name, sources, { bundleId, team, version, build }) {
  if (project.pbxTargetByName(name) || project.pbxTargetByName(`"${name}"`)) return project;
  const iosMin = iosMinTarget(project);

  const objects = project.hash.project.objects;
  objects.PBXTargetDependency = objects.PBXTargetDependency || {};
  objects.PBXContainerItemProxy = objects.PBXContainerItemProxy || {};

  const group = project.addPbxGroup(
    [...sources, `${name}-Info.plist`, `${name}.entitlements`],
    name,
    name,
  );
  project.addToPbxGroup(group.uuid, project.getFirstProject().firstProject.mainGroup);

  const target = project.addTarget(name, 'app_extension', name, `${bundleId}.${name}`);
  project.addBuildPhase(sources, 'PBXSourcesBuildPhase', 'Sources', target.uuid);
  project.addBuildPhase([], 'PBXResourcesBuildPhase', 'Resources', target.uuid);
  project.addBuildPhase([], 'PBXFrameworksBuildPhase', 'Frameworks', target.uuid);

  const configurations = project.pbxXCBuildConfigurationSection();
  for (const key of Object.keys(configurations)) {
    const settings = configurations[key]?.buildSettings;
    if (settings?.PRODUCT_NAME !== `"${name}"`) continue;
    Object.assign(settings, {
      CODE_SIGN_ENTITLEMENTS: `${name}/${name}.entitlements`,
      CODE_SIGN_STYLE: 'Automatic',
      CURRENT_PROJECT_VERSION: build,
      GENERATE_INFOPLIST_FILE: 'NO',
      INFOPLIST_FILE: `${name}/${name}-Info.plist`,
      IPHONEOS_DEPLOYMENT_TARGET: iosMin,
      MARKETING_VERSION: version,
      SWIFT_VERSION: '5.0',
      TARGETED_DEVICE_FAMILY: '"1,2"',
      ...(team ? { DEVELOPMENT_TEAM: team } : {}),
    });
  }
  if (team) project.addTargetAttribute('DevelopmentTeam', team, target);
  return project;
}

function targetOptions(config, bundleId) {
  return {
    bundleId,
    team: config.ios?.appleTeamId ?? null,
    version: config.version ?? '1.0.0',
    build: config.ios?.buildNumber ?? '1',
  };
}

module.exports = { IOS_MIN_TARGET, addExtension, targetOptions };
