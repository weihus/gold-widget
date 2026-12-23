import { rangePosition, type Product, type Quote } from './quotes.js';

export type Point = { at: number; price: number };
export type History = {
  tradeDate: string;
  points: Point[];
  baseline: number | null;
  baselineDate: string | null;
  pauses: [number, number][];
};
export type Feed = { kind: 'history'; history: History } | { kind: 'unavailable'; reason: string };
export type HistoryBatch = Record<Product, Feed>;
export type ChartPoint = Point & { x: number; y: number };
const MINUTE = 60_000;

export function geometry(history: History, width = 230, height = 42) {
  const { points, baseline, pauses } = history;
  const empty = { points: [] as ChartPoint[], path: '', isolated: [] as ChartPoint[], baselineY: null as number | null };
  if (!points.length) return empty;
  const first = points[0];
  const last = points[points.length - 1];
  let low = baseline ?? first.price;
  let high = low;
  for (const point of points) {
    low = Math.min(low, point.price);
    high = Math.max(high, point.price);
  }
  const pad = high === low ? Math.max(high * 0.0005, 0.01) : (high - low) * 0.13;
  const y = (price: number) => (height - 6) - (height - 12) * rangePosition(price, low - pad, high + pad);
  const elapsed = (at: number) => {
    const time = at - first.at;
    let compressed = time;
    for (const [start, end] of pauses) {
      const overlap = Math.min(at, end) - Math.max(first.at, start);
      if (overlap > 0) compressed -= overlap * (1 - Math.min(MINUTE / (end - start), 1));
    }
    return compressed;
  };
  const span = elapsed(last.at);
  const coords = points.map(point => ({
    ...point, x: span <= 0 ? width / 2 : 6 + elapsed(point.at) / span * (width - 12), y: y(point.price),
  }));
  const adjacent = (a: ChartPoint, b: ChartPoint) => Math.floor(b.at / MINUTE) - Math.floor(a.at / MINUTE) === 1;
  let path = '';
  const isolated: ChartPoint[] = [];
  for (let i = 0; i < coords.length; i++) {
    const point = coords[i];
    const previous = i > 0 && adjacent(coords[i - 1], point);
    const next = i + 1 < coords.length && adjacent(point, coords[i + 1]);
    if (previous || next) path += `${previous ? 'L' : 'M'}${point.x.toFixed(2)} ${point.y.toFixed(2)} `;
    if (!previous && !next && i !== coords.length - 1) isolated.push(point);
  }
  return { points: coords, path: path.trim(), isolated, baselineY: baseline === null ? null : y(baseline) };
}

export function nearestPoint(points: ChartPoint[], x: number): number {
  let lo = 0;
  let hi = points.length - 1;
  if (hi < 0) return -1;
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2);
    if (points[mid].x < x) lo = mid + 1;
    else hi = mid;
  }
  return lo > 0 && x - points[lo - 1].x <= points[lo].x - x ? lo - 1 : lo;
}

export function recordQuote(record: History | undefined, quote: Quote, now: number): History | undefined {
  if (!quote.recordable || quote.quotedAt > now || now - quote.quotedAt >= 180_000) return record;
  const point = { at: quote.quotedAt, price: quote.price };
  if (!record || record.baseline !== quote.reference) {
    return { tradeDate: '', points: [point], baseline: quote.reference, baselineDate: null, pauses: [] };
  }
  const last = record.points.at(-1);
  if (last && point.at < last.at) return record;
  const points = record.points.filter(item => item.at >= now - 24 * 60 * MINUTE);
  if (last && Math.floor(last.at / MINUTE) === Math.floor(point.at / MINUTE)) points.pop();
  points.push(point);
  return { ...record, points };
}
