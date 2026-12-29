import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { configurePlay } from './with-play-distribution.js';

test('only the Play property excludes the APK updater before Expo resolves modules', () => {
  const template = 'expoAutolinking.useExpoModules()';
  const settings = configurePlay(template);
  assert.match(settings, /if \(providers.gradleProperty\('rvGooglePlay'\).orNull == 'true'\) \{\s+expoAutolinking\.exclude = .*\+ \['app-updater'\]\s+\}\s+expoAutolinking\.useExpoModules\(\)/);
  assert.equal(configurePlay(settings), settings);
  assert.throws(() => configurePlay(''), /autolinking call not found/);
});

test('require both architectures and reject installer permissions, components and bytecode', t => {
  const dir = mkdtempSync(join(tmpdir(), 'rv-play-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bundle = join(dir, 'test.aab');
  const check = fileURLToPath(new URL('../scripts/check-play-bundle.py', import.meta.url));
  function verify(manifest, dex, abis = ['arm64-v8a', 'x86_64']) {
    const build = spawnSync('python3', ['-c', `
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'w') as bundle:
    bundle.writestr('base/manifest/AndroidManifest.xml', sys.argv[2])
    bundle.writestr('base/dex/classes2.dex', sys.argv[3])
    for abi in sys.argv[4:]:
        bundle.writestr(f'base/lib/{abi}/libreactnative.so', b'')
`, bundle, manifest, dex, ...abis]);
    assert.equal(build.status, 0);
    return spawnSync('python3', [check, bundle], { encoding: 'utf8' });
  }
  assert.equal(verify('dev.marcdown.rocketvibe', 'Lcom/rocketvibe/voice/').status, 0);
  assert.match(verify('', '', ['arm64-v8a']).stderr, /lacks React Native for x86_64/);
  assert.match(verify('android.permission.REQUEST_INSTALL_PACKAGES', '').stderr, /contains REQUEST_INSTALL_PACKAGES/);
  assert.match(verify('com.rocketvibe.updater.UpdateResultReceiver', '').stderr, /contains com.rocketvibe.updater/);
  assert.match(verify('', 'Lcom/rocketvibe/updater/AppUpdaterModule;').stderr, /contains the APK updater/);
});
