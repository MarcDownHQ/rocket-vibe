Pod::Spec.new do |s|
  s.name = 'RVCryptoNative'
  s.version = '1.0.0'
  s.summary = 'Rocket Vibe CryptoNative bridge'
  s.author = 'Rocket Vibe'
  s.homepage = 'https://github.com/MarcDownHQ/rocket-vibe'
  s.license = { :type => 'MIT' }
  s.platforms = { :ios => '16.4' }
  s.source = { :git => '' }
  s.static_framework = true
  s.dependency 'ExpoModulesCore'
  s.pod_target_xcconfig = { 'DEFINES_MODULE' => 'YES' }
  s.source_files = '**/*.{swift,h}'
  s.public_header_files = 'RVNative.h', 'Generated/rv_crypto_mobileFFI.h'
  s.libraries = 'rv_ios', 'c++', 'z'
  s.frameworks = 'Security', 'SystemConfiguration'
  s.script_phase = {
    :name => 'Build iOS Rust engines',
    :execution_position => :before_compile,
    :script => 'bash "$PODS_TARGET_SRCROOT/../../../scripts/ios-native.sh" build'
  }
end
