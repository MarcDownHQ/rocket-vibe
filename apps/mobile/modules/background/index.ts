import { requireOptionalNativeModule } from 'expo-modules-core';
import type { NativeModule } from 'expo-modules-core';

type Events = {
  /** Time to see whether each connection still lives: every quarter of an hour, and when the network changes. */
  check: () => void;
  /** The chosen accounts changed, from the settings or the notification's Stop. */
  changed: () => void;
};

declare class BackgroundNative extends NativeModule<Events> {
  /** The accounts received with the app closed, by server URL. */
  accounts(): string[];
  set(account: string, on: boolean): Promise<void>;
  /** Keeps the processor running a few seconds, long enough to read and announce a message. */
  stayAwake(): void;
  /** Whether Android lets the app keep its connection while the phone sleeps. */
  unrestricted(): boolean;
  askUnrestricted(): void;
}

/** Android only: null on iOS, which lets no app keep a connection, and in a build without the module. */
export const Background = requireOptionalNativeModule<BackgroundNative>('RocketVibeBackground');
