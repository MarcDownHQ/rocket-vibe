Pod::Spec.new do |s|
  s.name = 'RVVoice'
  s.version = '1.0.0'
  s.summary = 'Rocket Vibe Voice bridge'
  s.author = 'Rocket Vibe'
  s.homepage = 'https://github.com/MarcDownHQ/rocket-vibe'
  s.license = { :type => 'MIT' }
  s.platforms = { :ios => '16.4' }
  s.source = { :git => '' }
  s.static_framework = true
  s.dependency 'ExpoModulesCore'
  s.pod_target_xcconfig = { 'DEFINES_MODULE' => 'YES' }
  s.source_files = '**/*.swift'
  s.resources = 'Generated/*.wav'
  s.dependency 'RVCryptoNative'
  s.dependency 'NotificationReply'
  s.dependency 'LiveKitClient', '2.0.18'
  s.dependency 'LiveKitWebRTC'
end
