import { invoke } from '@tauri-apps/api/core';
import { defaults, desktop, preferences, scales, updatePreference, watchPreferences, type PreferencePatch, type PreferenceView } from './preferences';
import { beijingIso, chart } from './chart';
import { recordQuote, type History, type HistoryBatch } from './intraday';
import {
  applyOutcome, emptyCache, products, quoteView, retryDelay,
  type FetchOutcome, type Product, type QuoteView,
} from './quotes';

const names = {
  domestic: { name: '上金所 Au99.99', short: '国内', unit: '元/克' },
  london: { name: '伦敦金', short: '伦敦金', unit: '美元/盎司' },
  converted: { name: '伦敦金折算价', short: '折算价', unit: '元/克' },
};

const systemTheme = matchMedia('(prefers-color-scheme: dark)');

if (desktop) {
  document.body.dataset.native = "true";
} else {
  const wallpaper = new URLSearchParams(location.search).get('wallpaper');
  if (wallpaper === 'light' || wallpaper === 'dark') document.body.dataset.wallpaper = wallpaper;
}

function element(selector: string): HTMLElement {
  const node = document.querySelector(selector);
  if (!(node instanceof HTMLElement)) throw new Error(`缺少界面元素 ${selector}`);
  return node;
}

const widget = element('.widget');
const instrument = element('.instrument');
const shortName = element('.short-name');
const unit = element('.unit');
const meta = element('.meta');
const status = element('.status');
const updated = element('.updated') as HTMLTimeElement;
const price = element('.price');
const change = element('.change');
const paintChart = chart(element('.intraday'));
const histories: Partial<Record<Product, History>> = {};
const recordings: Partial<Record<Product, History>> = {};
const historyProblems: Partial<Record<Product, string>> = {};
let historyPolling = false;
let historyTimer: ReturnType<typeof setTimeout> | undefined;
const cache = emptyCache();
const priceFormatter = new Intl.NumberFormat('zh-CN', {
  useGrouping: false, minimumFractionDigits: 2, maximumFractionDigits: 2,
});
const changeFormatter = new Intl.NumberFormat('zh-CN', {
  style: 'percent', signDisplay: 'exceptZero', minimumFractionDigits: 2, maximumFractionDigits: 2,
});

let currentPreferences = defaults;
let revision = -1;
let readyToPoll = false;
let product: Product = defaults.product;
let simulateOffline = false;
let simulateStale = false;
let displayedPriceProduct: Product | undefined;
let priceAnimation: Animation | undefined;
let failures = 0;
let pollVersion = 0;
let polling = false;
let pollTimer: ReturnType<typeof setTimeout> | undefined;
const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)');

function writeText(node: HTMLElement, value: string) {
  if (node.textContent !== value) node.textContent = value;
}

function statusLabel(view: QuoteView) {
  switch (view.status) {
    case 'waiting': return '取价中';
    case 'fresh': return '';
    case 'closed': return '休市';
    case 'stale': return simulateStale ? '模拟过期' : '已过期';
    case 'failed': {
      if (simulateOffline) return '模拟断网';
      if (view.reason === '请求超时') return '请求超时';
      if (view.reason === '连接失败') return '连接失败';
      if (view.reason.includes('行情时间')) return '时间异常';
      if (view.reason.includes('响应') || view.reason.includes('未返回') || view.reason.includes('缺少')) return '无有效行情';
      return '接口异常';
    }
  }
}

function renderChart() {
  const history = histories[product];
  const record = history ? undefined : recordings[product];
  const drawn = history ?? record;
  const problem = historyProblems[product];
  const first = drawn?.points[0];
  const start = first ? beijingIso(first.at) : '';
  const clock = start ? start.slice(11, 16) : '';
  const label = record ? `记录自 ${clock}` : history
    ? product === 'converted' ? `分时起点 ${clock}` : product === 'domestic' ? '上金所官网分时' : '伦敦金分时'
    : problem || simulateOffline ? '分时暂无' : '分时加载中';
  const visibleLabel = history && (problem || simulateOffline) ? `${label} · 缓存` : label;
  const detail = [
    history?.tradeDate ? `交易日 ${history.tradeDate}` : record ? '启动后记录（非完整分时）' : '',
    start ? `起点 ${start.slice(0, 10)} ${clock}（北京时间）` : '',
    product === 'converted' ? '仅使用伦敦金与在岸汇率完整时间相同的报价' : '',
    simulateOffline ? '模拟断网' : problem ?? '',
  ].filter(Boolean).join('；');
  const baseLabel = product === 'domestic' ? '官网昨收' : product === 'london' ? '昨结算' : '折算昨基准';
  paintChart(drawn, visibleLabel, names[product].unit, detail, baseLabel);
}

function render() {
  const now = Date.now();
  const selected = cache[product];
  const view: QuoteView = simulateOffline
    ? { quote: selected.quote, status: 'failed', reason: '开发模式：模拟断网' }
    : simulateStale && selected.quote
      ? { quote: selected.quote, status: 'stale', reason: '开发模式：按过期状态显示最后一条真实报价' }
      : quoteView(product, selected, now);
  const quote = view.quote;
  const { name, short, unit: priceUnit } = names[product];
  widget.dataset.status = view.status;
  widget.setAttribute('aria-label', `${name}，${priceUnit}`);
  writeText(instrument, name);
  writeText(shortName, short);
  writeText(unit, priceUnit);
  writeText(status, statusLabel(view));
  const day = quote ? beijingIso(quote.quotedAt).slice(0, 10) : '';
  const clock = quote ? beijingIso(quote.quotedAt).slice(11, 19) : '';
  const dayPrefix = day && day !== beijingIso(now).slice(0, 10) ? `${day.slice(5)} ` : '';
  writeText(updated, quote ? `${dayPrefix}${clock.slice(0, 5)}` : '');
  updated.dateTime = quote ? new Date(quote.quotedAt).toISOString() : '';
  const fullTime = quote ? `${day} ${clock}（北京时间）` : '';
  updated.setAttribute('aria-label', quote ? `最后行情时间 ${fullTime}` : '');
  meta.title = quote ? `${view.reason} · 最后行情 ${fullTime}` : view.reason;
  status.setAttribute('aria-label', view.reason);

  const nextPrice = quote ? priceFormatter.format(quote.price) : '—';
  if (price.textContent !== nextPrice) {
    if (displayedPriceProduct === product && price.textContent !== '—' && quote && !reduceMotion.matches) {
      priceAnimation?.cancel();
      priceAnimation = price.animate([{ opacity: 0.64 }, { opacity: 1 }], { duration: 200 });
    }
    writeText(price, nextPrice);
  }
  displayedPriceProduct = product;
  writeText(change, quote ? changeFormatter.format(quote.changePercent / 100) : '');
  change.dataset.direction = !quote || quote.changePercent === 0 ? 'flat' : quote.changePercent > 0 ? 'up' : 'down';
  renderChart();
}

async function getQuotes(): Promise<FetchOutcome> {
  if (desktop) return invoke<FetchOutcome>('fetch_quotes');
  if (!import.meta.env.DEV) return { kind: 'failure', reason: '请在桌面应用中获取行情' };
  const response = await fetch('/__gold/quotes', { cache: 'no-store' });
  if (!response.ok) return { kind: 'failure', reason: `行情预览 HTTP ${response.status}` };
  return response.json();
}

async function poll() {
  if (polling) return;
  polling = true;
  const version = pollVersion;
  const started = performance.now();
  let outcome: FetchOutcome;
  try {
    outcome = simulateOffline ? { kind: 'failure', reason: '模拟断网' } : await getQuotes();
  } catch {
    outcome = { kind: 'failure', reason: '连接失败' };
  }
  polling = false;
  if (version !== pollVersion) {
    void poll();
    return;
  }
  const now = Date.now();
  const failed = applyOutcome(cache, outcome, now);
  // The domestic curve must never contain a Sina quote. Converted live snapshots
  // are recordable only when Rust has verified that both full timestamps match.
  for (const product of ['london', 'converted'] as const) {
    const { quote, problem } = cache[product];
    if (quote && !problem) {
      const record = recordQuote(recordings[product], quote, now);
      if (record) recordings[product] = record;
    }
  }
  failures = failed || simulateOffline ? failures + 1 : 0;
  render();
  const delay = Math.max(0, retryDelay(failures, currentPreferences.refreshSeconds * 1_000) - (performance.now() - started));
  pollTimer = setTimeout(() => { void poll(); }, delay);
}

async function pollHistory() {
  if (historyPolling || simulateOffline) return;
  historyPolling = true;
  const started = performance.now();
  const version = pollVersion;
  try {
    const received = desktop ? await invoke<HistoryBatch>('fetch_history') : await browserHistory();
    if (version !== pollVersion) return;
    for (const product of products) {
      const result = received[product];
      if (result.kind === 'history' && result.history.points.length) {
        const prior = histories[product];
        const older = prior && (result.history.tradeDate < prior.tradeDate
          || (result.history.tradeDate === prior.tradeDate
            && result.history.points.at(-1)!.at < prior.points.at(-1)!.at));
        if (older) {
          historyProblems[product] = '分时响应早于缓存';
        } else {
          histories[product] = result.history;
          delete historyProblems[product];
        }
      } else {
        historyProblems[product] = result.kind === 'unavailable' ? result.reason : '暂无有效分时';
      }
    }
  } catch {
    if (version === pollVersion) {
      for (const product of products) historyProblems[product] = '未能取得分时';
    }
  } finally {
    historyPolling = false;
    if (version !== pollVersion && !simulateOffline) void pollHistory();
    if (version === pollVersion) {
      renderChart();
      const delay = Math.max(0, 60_000 - (performance.now() - started));
      historyTimer = setTimeout(() => { void pollHistory(); }, delay);
    }
  }
}

async function browserHistory(): Promise<HistoryBatch> {
  if (!import.meta.env.DEV) throw new Error('分时仅在桌面应用或开发预览提供');
  const response = await fetch('/__gold/history', { cache: 'no-store' });
  if (!response.ok) throw new Error(`分时预览 HTTP ${response.status}`);
  return response.json();
}

function toggleOffline() {
  simulateOffline = !simulateOffline;
  pollVersion++;
  failures = 0;
  clearTimeout(pollTimer);
  clearTimeout(historyTimer);
  render();
  void poll();
  if (!simulateOffline) void pollHistory();
}

function applyPreferences(view: PreferenceView) {
  if (view.revision < revision) return;
  revision = view.revision;
  const previousInterval = currentPreferences.refreshSeconds;
  currentPreferences = view.settings;
  product = currentPreferences.product;
  widget.dataset.shape = currentPreferences.shape;
  widget.dataset.invertColors = String(currentPreferences.invertColors);
  document.documentElement.dataset.theme = currentPreferences.theme;
  widget.style.setProperty('--widget-scale', String(scales[currentPreferences.size]));
  widget.style.setProperty('--background-opacity', String(currentPreferences.backgroundOpacity / 100));
  widget.style.setProperty('--text-opacity', String(currentPreferences.textOpacity / 100));
  render();
  if (readyToPoll && !polling && failures === 0 && currentPreferences.refreshSeconds !== previousInterval) {
    clearTimeout(pollTimer);
    void poll();
  }
}

function changePreference(patch: PreferencePatch) {
  void updatePreference(patch).then(applyPreferences).catch(error => console.error('更改设置失败', error));
}

window.addEventListener('keydown', (event) => {
  if (event.repeat || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  switch (event.key) {
    case 'F2':
      event.preventDefault();
      changePreference({ kind: 'shape', value: currentPreferences.shape === 'card' ? 'mini' : 'card' });
      break;
    case 'F3':
      event.preventDefault();
      changePreference({ kind: 'theme', value: (currentPreferences.theme === 'system' ? systemTheme.matches : currentPreferences.theme === 'dark') ? 'light' : 'dark' });
      break;
    case 'F4':
      event.preventDefault();
      changePreference({ kind: 'product', value: products[(products.indexOf(product) + 1) % products.length] });
      break;
    case 'F6':
      event.preventDefault();
      if (desktop) void invoke('open_settings').catch(error => console.error('打开设置失败', error));
      else if (import.meta.env.DEV) window.open('/settings.html', 'gold-widget-settings');
      break;
    case 'F8':
      if (import.meta.env.DEV) {
        event.preventDefault();
        toggleOffline();
      }
      break;
    case 'F9':
      if (import.meta.env.DEV) {
        event.preventDefault();
        simulateStale = !simulateStale;
        render();
      }
      break;
    case 'Escape':
      if (desktop) {
        event.preventDefault();
        void invoke('hide_widget').catch(error => console.error('隐藏窗口失败', error));
      }
      break;
  }
});

render();
async function start() {
  try {
    await watchPreferences(applyPreferences);
    applyPreferences(await preferences());
  } catch (error) { console.error('读取设置失败，使用默认值', error); }
  readyToPoll = true;
  void poll();
  void pollHistory();
}
void start();
// Keep aging the cached quote even while a failed feed is in backoff.
setInterval(render, 5_000);
