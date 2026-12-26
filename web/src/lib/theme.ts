import { useSyncExternalStore } from 'react';
import type { ITheme } from '@xterm/xterm';

export const THEMES = [{ value: 'light', label: 'Light' }, { value: 'dark', label: 'Dark' }, { value: 'system', label: 'System' }] as const;
export type Theme = (typeof THEMES)[number]['value'];

export const parseTheme = (stored: string | null): Theme => THEMES.find(({ value }) => value === stored)?.value ?? 'system';
export const isDark = (theme: Theme, systemDark: boolean) => (theme === 'system' ? systemDark : theme === 'dark');

const systemQuery = '(prefers-color-scheme: dark)';
export function useSystemDark() {
  return useSyncExternalStore((notify) => {
    const media = matchMedia(systemQuery);
    media.addEventListener('change', notify);
    return () => media.removeEventListener('change', notify);
  }, () => matchMedia(systemQuery).matches);
}

export function terminalTheme(color: (token: string) => string, dark: boolean): ITheme {
  return {
    background: color('surface'), foreground: color('ink'), cursor: color('accent'),
    cursorAccent: color('surface'), selectionBackground: color('accent-tint'),
    black: color(dark ? 'surface-3' : 'ink'), red: color('danger'), green: color('ok'), yellow: color('warn'),
    blue: color('term-dir'), magenta: color('code-str'), cyan: color('accent'), white: color(dark ? 'ink' : 'surface-3'),
    brightBlack: color('muted'), brightRed: color('danger'), brightGreen: color('ok'),
    brightYellow: color('warn'), brightBlue: color('code-fn'), brightMagenta: color('code-str'),
    brightCyan: color('accent'), brightWhite: color('ink'),
  };
}
