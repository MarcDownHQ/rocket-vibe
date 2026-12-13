Pod::Spec.new do |s|
  s.name = 'RVArchive'
  s.version = '1.0.0'
  s.summary = 'Rocket Vibe Archive bridge'
  s.author = 'Rocket Vibe'
  s.homepage = 'https://github.com/MarcDownHQ/rocket-vibe'
  s.license = { :type => 'MIT' }
  s.platforms = { :ios => '16.4' }
  s.source = { :git => '' }
  s.static_framework = true
  s.dependency 'ExpoModulesCore'
  s.pod_target_xcconfig = { 'DEFINES_MODULE' => 'YES' }
  s.source_files = '**/*.swift'
  s.dependency 'RVCryptoNative'
end
