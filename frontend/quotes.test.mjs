import assert from 'node:assert/strict';
import test from 'node:test';
import {
  applyOutcome, emptyCache, products, quoteView, rangePosition, retryDelay, STALE_MS,
} from '../.test-build/quotes.js';

const now = Date.parse('2026-12-23T20:40:00+08:00');
const quote = (quotedAt = now) => ({ price: 779, high: 781, low: 770, changePercent: 1, quotedAt });
const success = (sample) => ({
  kind: 'success', quotes: Object.fromEntries(products.map((product) => [product, { kind: 'quote', quote: sample }])),
});

test('freshness is controlled by the source timestamp, not HTTP success', () => {
  const cache = emptyCache();
  assert.equal(quoteView('domestic', cache.domestic, now).status, 'waiting');
  assert.equal(applyOutcome(cache, success(quote()), now), false);
  assert.equal(quoteView('domestic', cache.domestic, now + STALE_MS - 1).status, 'fresh');
  assert.equal(applyOutcome(cache, success(quote()), now + STALE_MS), false);
  assert.equal(quoteView('domestic', cache.domestic, now + STALE_MS).status, 'stale');
  assert.equal(cache.domestic.quote.quotedAt, now);
});

test('failures preserve valid quotes, partially successful responses still update', () => {
  const cache = emptyCache();
  const result = success(quote());
  result.quotes.converted = { kind: 'unavailable', reason: '缺少汇率' };
  assert.equal(applyOutcome(cache, result, now), true);
  assert.equal(quoteView('converted', cache.converted, now).reason, '缺少汇率');
  assert.equal(quoteView('london', cache.london, now).status, 'fresh');
  const error = { kind: 'failure', reason: '请求超时' };
  assert.equal(applyOutcome(cache, error, now + 5_000), true);
  assert.equal(quoteView('london', cache.london, now + 5_000).status, 'failed');
  assert.equal(cache.london.quote.quotedAt, now);
  assert.equal(applyOutcome(cache, success(quote(now + 10_000)), now + 10_000), false);
  assert.equal(quoteView('converted', cache.converted, now + 10_000).status, 'fresh');
});

test('future or out-of-order timestamps do not erase the last good quote', () => {
  const cache = emptyCache();
  applyOutcome(cache, success(quote()), now);
  for (const timestamp of [now - 1, now + 60_001]) {
    assert.equal(applyOutcome(cache, success(quote(timestamp)), now), true);
    assert.equal(cache.domestic.quote.quotedAt, now);
    assert.equal(quoteView('domestic', cache.domestic, now).status, 'failed');
  }
});

test('known closures are neutral and do not count toward failure backoff', () => {
  const sunday = Date.parse('2026-12-27T12:00:00+08:00');
  const cache = emptyCache();
  applyOutcome(cache, success(quote()), now);
  assert.equal(applyOutcome(cache, { kind: 'failure', reason: '连接失败' }, sunday), false);
  for (const product of products) {
    const view = quoteView(product, cache[product], sunday);
    assert.equal(view.status, 'closed');
    assert.equal(view.quote.price, 779);
  }
  const afternoon = Date.parse('2026-12-23T17:00:00+08:00');
  assert.equal(quoteView('domestic', cache.domestic, afternoon).status, 'closed');
  const beforeFx = Date.parse('2026-12-23T08:30:00+08:00');
  assert.equal(quoteView('converted', cache.converted, beforeFx).status, 'closed');
  assert.equal(quoteView('domestic', {}, now).status, 'waiting');
});

test('backoff is 5, 10, 20, 40, then 60 seconds max', () => {
  assert.deepEqual([0, 1, 2, 3, 4, 99].map(failures => retryDelay(failures)), [5000, 10000, 20000, 40000, 60000, 60000]);
  assert.deepEqual([0, 1, 2, 3, 4, 5].map(failures => retryDelay(failures, 3000)), [3000, 6000, 12000, 24000, 48000, 60000]);
  assert.equal(retryDelay(3, 60_000), 60_000);
});

test('flat range centers the dot; outside the range clamps it to the endpoint', () => {
  assert.equal(rangePosition(790, 790, 790), 0.5);
  assert.equal(rangePosition(789, 790, 791), 0);
  assert.equal(rangePosition(792, 790, 791), 1);
  assert.equal(rangePosition(795, 790, 800), 0.5);
});
