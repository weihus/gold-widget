export const REFRESH_MS = 5_000;
export const STALE_MS = 180_000;
const FUTURE_TOLERANCE_MS = 60_000;

export const products = ['domestic', 'london', 'converted'] as const;
export type Product = typeof products[number];
export type Quote = {
  price: number;
  high: number;
  low: number;
  changePercent: number;
  quotedAt: number;
  reference: number;
  recordable: boolean;
};
export type Asset = { kind: 'quote'; quote: Quote } | { kind: 'unavailable'; reason: string };
export type FetchOutcome =
  | { kind: 'success'; quotes: Record<Product, Asset> }
  | { kind: 'failure'; reason: string };
export type QuoteState = { quote?: Quote; problem?: string };
export type QuoteCache = Record<Product, QuoteState>;
export type Status = 'waiting' | 'fresh' | 'stale' | 'closed' | 'failed';
export type QuoteView = { status: Status; quote?: Quote; reason: string };

export function emptyCache(): QuoteCache {
  return { domestic: {}, london: {}, converted: {} };
}

export function applyOutcome(cache: QuoteCache, outcome: FetchOutcome, now: number): boolean {
  let failed = false;
  for (const product of products) {
    const target = cache[product];
    let problem: string | undefined;
    if (outcome.kind === 'failure') {
      problem = outcome.reason;
    } else {
      const asset = outcome.quotes[product];
      if (asset.kind === 'unavailable') {
        problem = asset.reason;
      } else if (asset.quote.quotedAt > now + FUTURE_TOLERANCE_MS) {
        problem = '行情时间异常（晚于当前时间）';
      } else if (target.quote && asset.quote.quotedAt < target.quote.quotedAt) {
        problem = '接口返回的行情时间倒退';
      } else {
        target.quote = asset.quote;
      }
    }
    target.problem = problem;
    if (problem && scheduledClosure(product, now) === undefined) failed = true;
  }
  return failed;
}

function beijingClock(now: number) {
  // Beijing has no daylight-saving time. Use UTC getters rather than the user's local time zone.
  const date = new Date(now + 8 * 60 * 60_000);
  return { day: date.getUTCDay(), minute: date.getUTCHours() * 60 + date.getUTCMinutes() };
}

function weekday(day: number) {
  return day >= 1 && day <= 5;
}

function scheduledClosure(product: Product, now: number): string | undefined {
  const { day, minute } = beijingClock(now);
  const previousDay = (day + 6) % 7;
  if (product === 'domestic') {
    const daySession = weekday(day) && minute >= 9 * 60 && minute < 15 * 60 + 30;
    const nightSession = (weekday(day) && minute >= 20 * 60)
      || (weekday(previousDay) && minute < 2 * 60 + 30);
    return daySession || nightSession ? undefined : '上金所常规休市时段';
  }
  // Only assert London weekend closure well away from season-specific opening/closing times.
  if (day === 0 || (day === 6 && minute >= 12 * 60) || (day === 1 && minute < 5 * 60)) {
    return '伦敦金周末休市';
  }
  if (product === 'converted') {
    const fxOpen = (weekday(day) && minute >= 9 * 60 + 30)
      || (weekday(previousDay) && minute < 3 * 60);
    if (!fxOpen) return '在岸人民币常规休市时段';
  }
  return undefined;
}

export function quoteView(product: Product, state: QuoteState, now: number): QuoteView {
  const { quote, problem } = state;
  const closure = scheduledClosure(product, now);
  if (closure) return { quote, status: 'closed', reason: closure };
  if (problem) return { quote, status: 'failed', reason: problem };
  if (!quote) return { status: 'waiting', reason: '正在取价' };
  if (now - quote.quotedAt >= STALE_MS) {
    return { quote, status: 'stale', reason: '行情时间超过 3 分钟未推进' };
  }
  return { quote, status: 'fresh', reason: '行情时间（北京时间）' };
}

export function retryDelay(consecutiveFailures: number, refreshMs = REFRESH_MS): number {
  return Math.min(60_000, refreshMs * 2 ** Math.min(5, consecutiveFailures));
}

export function rangePosition(price: number, low: number, high: number): number {
  return high === low ? 0.5 : Math.max(0, Math.min(1, (price - low) / (high - low)));
}
