import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { desktop, preferences, updatePreference, watchPreferences, type Preferences, type PreferencePatch, type PreferenceView } from './preferences';

const form = document.querySelector<HTMLFormElement>('#preferences')!;
const message = document.querySelector<HTMLParagraphElement>('#message')!;
const version = document.querySelector<HTMLOutputElement>('#version')!;
const updates = document.querySelector<HTMLButtonElement>('#updates')!;
const hotkey = document.querySelector<HTMLInputElement>('#hotkey')!;
const shortcutHint = document.querySelector<HTMLParagraphElement>('#shortcut-hint')!;
const pendingSliders = new Map<Element, ReturnType<typeof setTimeout>>();
let latest: PreferenceView | undefined;
let queue = Promise.resolve();

function notice(text: string, error = false) {
  message.textContent = text;
  message.dataset.error = String(error);
}

function show(view: PreferenceView, resetEdited = false) {
  if (latest && view.revision < latest.revision) return;
  const oldHotkey = latest?.settings.hotkey;
  latest = view;
  version.value = view.version ? `v${view.version}` : '浏览器预览';
  updates.disabled = !view.updaterAvailable;
  updates.title = view.updaterAvailable ? '' : '仅支持启用签名更新的 Windows 安装版';
  document.documentElement.dataset.theme = view.settings.theme;
  for (const [name, value] of Object.entries(view.settings)) {
    const input = form.elements.namedItem(name);
    if (!(input instanceof HTMLInputElement || input instanceof HTMLSelectElement)) continue;
    if (!resetEdited && pendingSliders.has(input)) continue;
    if (input === hotkey && !resetEdited && oldHotkey === value && document.activeElement === hotkey) continue;
    if (input instanceof HTMLInputElement && input.type === 'checkbox') input.checked = Boolean(value);
    else input.value = String(value);
    if (input instanceof HTMLInputElement && input.type === 'range') updateOutput(input);
  }
  form.querySelectorAll('fieldset').forEach(fieldset => { fieldset.disabled = false; });
  for (const name of ['alwaysOnTop', 'clickThrough', 'autostart', 'hotkey']) {
    const control = form.elements.namedItem(name) as HTMLInputElement;
    control.disabled = !desktop || (name === 'clickThrough' && !view.trayAvailable);
  }
  (document.querySelector('#apply-hotkey') as HTMLButtonElement).disabled = !desktop;
  shortcutHint.textContent = !desktop ? '浏览器仅预览外观；原生选项请在桌面程序中检查。'
    : view.shortcutActive ? '切换显示与隐藏；修改失败会保留原快捷键。' : '快捷键未注册，可能已被占用。请设置其他组合。';
}

function updateOutput(input: HTMLInputElement) {
  const output = form.querySelector<HTMLOutputElement>(`[data-display="${input.name}"]`);
  if (output) output.value = `${input.value}%`;
}

function send(patch: PreferencePatch) {
  queue = queue.then(async () => {
    try {
      show(await updatePreference(patch), patch.kind === 'hotkey');
      notice(desktop ? '已保存' : '已应用到浏览器预览');
    } catch (err) {
      if (latest && patch.kind !== 'hotkey') show(latest, true);
      notice(String(err), true);
    }
  });
}

form.addEventListener('change', (event) => {
  const input = event.target;
  if (!(input instanceof HTMLInputElement || input instanceof HTMLSelectElement) || input === hotkey || !input.name) return;
  if (input instanceof HTMLInputElement && !input.validity.valid) {
    notice('刷新间隔须在 3–60 秒之间。', true);
    if (latest) show(latest, true);
    return;
  }
  const timer = pendingSliders.get(input);
  if (timer) { clearTimeout(timer); pendingSliders.delete(input); }
  const value = input instanceof HTMLSelectElement ? input.value : input.type === 'checkbox' ? input.checked : input.valueAsNumber;
  send({ kind: input.name as keyof Preferences, value } as PreferencePatch);
});
form.addEventListener('input', (event) => {
  const input = event.target;
  if (!(input instanceof HTMLInputElement) || input.type !== 'range') return;
  updateOutput(input);
  clearTimeout(pendingSliders.get(input));
  pendingSliders.set(input, setTimeout(() => {
    pendingSliders.delete(input);
    send({ kind: input.name as 'textOpacity' | 'backgroundOpacity', value: input.valueAsNumber });
  }, 90));
});
form.addEventListener('submit', event => event.preventDefault());
const saveHotkey = () => { if (desktop) send({ kind: 'hotkey', value: hotkey.value }); };
document.querySelector('#apply-hotkey')?.addEventListener('click', saveHotkey);
hotkey.addEventListener('keydown', event => { if (event.key === 'Enter') { event.preventDefault(); saveHotkey(); } });
async function close() {
  await queue;
  if (desktop) await getCurrentWindow().close();
  else location.assign('/');
}
updates.addEventListener('click', () => {
  void invoke('request_update_check').catch(error => notice(String(error), true));
});
document.querySelector('#close')?.addEventListener('click', () => { void close(); });
window.addEventListener('keydown', event => { if (event.key === 'Escape') void close(); });

async function ready() {
  await watchPreferences(view => show(view));
  if (desktop) await listen<string>('settings-error', event => notice(event.payload, true));
  show(await preferences());
}
void ready().catch(err => notice(`无法读取设置：${err}`, true));
