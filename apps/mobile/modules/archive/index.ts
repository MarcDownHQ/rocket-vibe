import { requireOptionalNativeModule } from 'expo-modules-core';

/** One file of an archive: its name inside, the local file (`file://`), its date in ms, deflated or stored as is. */
export type ArchiveEntry = { name: string; path: string; time: number; compress: boolean };

type NativeArchive = {
  /** Writes the entries, in order, into a zip at `target` (`file://`), replacing it. Android only. */
  zip(target: string, entries: ArchiveEntry[]): Promise<void>;
};

export const Archive = requireOptionalNativeModule<NativeArchive>('Archive');
