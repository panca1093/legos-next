import { useSyncExternalStore } from 'react';
import { isTauri } from '@tauri-apps/api/core';

// Plain http on a tailnet IP is not a secure context: no service worker there, the app works without it.
export function registerServiceWorker() {
  if (!window.isSecureContext || !('serviceWorker' in navigator) || !import.meta.env.PROD) return;
  window.addEventListener('load', () => { void navigator.serviceWorker.register('/sw.js').catch(() => undefined); });
}

// A production bundle outside Tauri is served by a daemon, so the page origin is the node.
export function defaultNodeOrigin() {
  return import.meta.env.PROD && !isTauri() && /^https?:$/.test(location.protocol) ? location.origin : undefined;
}

const phoneQuery = '(max-width: 767px)';
export const isPhone = () => matchMedia(phoneQuery).matches;
export function usePhone() {
  return useSyncExternalStore((notify) => {
    const media = matchMedia(phoneQuery);
    media.addEventListener('change', notify);
    return () => media.removeEventListener('change', notify);
  }, isPhone);
}
