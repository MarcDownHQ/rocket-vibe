import { requireOptionalNativeModule } from 'expo-modules-core';

type NativeWebCookies = {
  /** Sign-in cookies for the provider. WebKit reads the shared store asynchronously. */
  get(url: string): string | Promise<string>;
  /** The system web view's own user agent, or null before the app's context exists. */
  userAgent(): string | null | Promise<string | null>;
  /** Empties the web views' cookie store. */
  clear(): Promise<void>;
};

export const WebCookies = requireOptionalNativeModule<NativeWebCookies>('WebCookies');
