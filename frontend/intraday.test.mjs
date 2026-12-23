import assert from 'node:assert/strict';
import test from 'node:test';
import { geometry, nearestPoint, recordQuote } from '../.test-build/intraday.js';

const min = 60_000;
const book = (points, baseline = null, pauses = []) => ({ tradeDate: '2026-12-24', baselineDate: null, points, baseline, pauses });
const point = (minute, price = 778) => ({ at: minute * min, price });

test('flat prices are horizontal and a distinct previous close stays inside the plot', () => {
  const plot = geometry(book([point(0), point(1), point(2)], 790));
  assert.equal(new Set(plot.points.map(p => p.y)).size, 1);
  assert(plot.baselineY >= 6 && plot.baselineY < plot.points[0].y);
  assert.match(plot.path, /^M.* L.* L/);
});

test('missing minutes break the trace and isolated points remain visible and inspectable', () => {
  const plot = geometry(book([point(0), point(1), point(4), point(8), point(9), point(14)]));
  assert.equal(plot.path.match(/M/g).length, 2);
  assert.deepEqual(plot.isolated.map(p => p.at), [4 * min]);
  const last = plot.points.at(-1);
  assert.equal(last.at, 14 * min);
  assert.equal(nearestPoint(plot.points, last.x), 5);
  const singleton = geometry(book([point(5)]));
  assert.equal(singleton.path, '');
  assert.equal(singleton.points[0].x, 115);
  assert.equal(singleton.points[0].y, 21);
});

test('compresses known closure but preserves unknown missing time', () => {
  const plot = geometry(book([point(0), point(5), point(400), point(401)], null, [[5 * min, 400 * min]]));
  const [a, b, c, d] = plot.points;
  assert(Math.abs((b.x - a.x) - 5 * (d.x - c.x)) < 1e-8);
  assert(Math.abs((c.x - b.x) - (d.x - c.x)) < 1e-8);
  assert.equal(plot.path.match(/M/g).length, 1);
});

test('session fallback stores only timely recordable quotes, continuously replacing the same minute', () => {
  const quote = { price: 778, low: 777, high: 779, reference: 777, recordable: true, quotedAt: 5 * min, changePercent: 1 };
  assert.equal(recordQuote(undefined, { ...quote, recordable: false }, 6 * min), undefined);
  assert.equal(recordQuote(undefined, quote, 9 * min), undefined);
  const recording = recordQuote(undefined, quote, 6 * min);
  const later = recordQuote(recording, { ...quote, price: 779, quotedAt: 5 * min + 1000 }, 6 * min);
  assert.deepEqual(later.points, [{ at: 5 * min + 1000, price: 779 }]);
  assert.equal(later.tradeDate, '');
});
