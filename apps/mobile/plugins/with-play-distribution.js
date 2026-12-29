const { withSettingsGradle } = require('expo/config-plugins');

const LINK = 'expoAutolinking.useExpoModules()';
const PLAY = `if (providers.gradleProperty('rvGooglePlay').orNull == 'true') {
  expoAutolinking.exclude = (expoAutolinking.exclude ?: []) + ['app-updater']
}
${LINK}`;

function configurePlay(settings) {
  if (settings.includes(PLAY)) return settings;
  if (!settings.includes(LINK)) throw new Error('with-play-distribution: Expo autolinking call not found');
  return settings.replace(LINK, PLAY);
}

module.exports = function withPlayDistribution(config) {
  return withSettingsGradle(config, config => {
    config.modResults.contents = configurePlay(config.modResults.contents);
    return config;
  });
};
module.exports.configurePlay = configurePlay;
