import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Product } from './quotes';

export type Theme = 'system' | 'light' | 'dark';
export type Shape = 'card' | 'mini';
export type WidgetSize = 'small' | 'medium' | 'large';
export type Preferences = {
  product: Product;
  refreshSeconds: number;
  theme: Theme;
  backgroundOpacity: number;
  textOpacity: number;
  shape: Shape;
  size: WidgetSize;
  alwaysOnTop: boolean;
  clickThrough: boolean;
  autostart: boolean;
  invertColors: boolean;
  hotkey: string;
};
export type PreferenceView = { settings: Preferences; revision: number; shortcutActive: boolean; trayAvailable: boolean; updaterAvailable: boolean; version: string };
export type PreferencePatch = { [K in keyof Preferences]: { kind: K; value: Preferences[K] } }[keyof Preferences];

export const desktop = isTauri();
export const defaults: Readonly<Preferences> = Object.freeze({
  product: 'domestic', refreshSeconds: 5, theme: 'system', backgroundOpacity: 96, textOpacity: 100,
  shape: 'card', size: 'medium', alwaysOnTop: true, clickThrough: false, autostart: false,
  invertColors: false, hotkey: 'Ctrl+Alt+G',
});
export const scales = { small: 0.9, medium: 1, large: 1.2 } as const;
const browserKey = 'gold-widget-development-preferences';
const browserChange = 'gold-widget-preview-changed';

function browserView(): PreferenceView {
  const fallback = { settings: { ...defaults }, revision: 0, shortcutActive: false, trayAvailable: false, updaterAvailable: false, version: '' };
  if (!import.meta.env.DEV) return fallback;
  try {
    const value = localStorage.getItem(browserKey);
    if (!value) return fallback;
    const stored: PreferenceView = JSON.parse(value);
    if (!stored.settings || !Number.isSafeInteger(stored.revision)) return fallback;
    const settings = { ...defaults, ...stored.settings };
    if (!['domestic', 'london', 'converted'].includes(settings.product)
      || !['system', 'light', 'dark'].includes(settings.theme)
      || !['card', 'mini'].includes(settings.shape)
      || !['small', 'medium', 'large'].includes(settings.size)
      || !(settings.refreshSeconds >= 3 && settings.refreshSeconds <= 60)
      || !(settings.backgroundOpacity >= 0 && settings.backgroundOpacity <= 100)
      || !(settings.textOpacity >= 30 && settings.textOpacity <= 100)) return fallback;
    return { ...fallback, settings, revision: stored.revision };
  } catch { return fallback; }
}

export async function preferences(): Promise<PreferenceView> {
  return desktop ? invoke<PreferenceView>('get_settings') : browserView();
}

export async function updatePreference(patch: PreferencePatch): Promise<PreferenceView> {
  if (desktop) return invoke<PreferenceView>('set_setting', { patch });
  if (!import.meta.env.DEV) throw new Error('请在桌面程序内更改设置');
  const previous = browserView();
  const next = { ...previous, revision: Math.max(Date.now(), previous.revision + 1), settings: { ...previous.settings, [patch.kind]: patch.value } };
  localStorage.setItem(browserKey, JSON.stringify(next));
  window.dispatchEvent(new Event(browserChange));
  return next;
}

export async function watchPreferences(onChange: (view: PreferenceView) => void) {
  if (desktop) return listen<PreferenceView>('settings-changed', event => onChange(event.payload));
  const storage = (event: StorageEvent) => { if (event.key === browserKey) onChange(browserView()); };
  const sameTab = () => onChange(browserView());
  window.addEventListener('storage', storage);
  window.addEventListener(browserChange, sameTab);
  return () => {
    window.removeEventListener('storage', storage);
    window.removeEventListener(browserChange, sameTab);
  };
}
