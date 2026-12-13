import { requireOptionalNativeModule } from 'expo-modules-core';

type NativeDownloads = {
  /**
   * Copies a LOCAL file (`file://…`) into Downloads or a location picked in Files.
   * Returns the URI of the created entry. Cancellation returns null on iOS.
   */
  save(source: string, name: string, type: string | null): Promise<string | null>;
};

export const Downloads = requireOptionalNativeModule<NativeDownloads>('Downloads');
