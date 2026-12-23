import assert from 'node:assert/strict';
import test from 'node:test';
import { updateManifest } from './update-manifest.mjs';

// Shape of test data only; actual cryptographic verification is done by Tauri.
const signature = Buffer.from('fixture '.repeat(20)).toString('base64');

test('publishes only the Windows x64 NSIS target and trims signature line endings', () => {
  const result = updateManifest('0.1.1', 'gold-widget-0.1.1-x64-setup.exe', `${signature}\r\n`);
  assert.deepEqual(result, {
    version: '0.1.1',
    platforms: { 'windows-x86_64-nsis': {
      url: 'https://github.com/weihus/gold-widget/releases/download/v0.1.1/gold-widget-0.1.1-x64-setup.exe',
      signature,
    } },
  });
});

test('rejects version mismatches, invalid versions, unsigned files and other targets', () => {
  assert.throws(() => updateManifest('0.1.2', 'gold-widget-0.1.1-x64-setup.exe', signature));
  assert.throws(() => updateManifest('v0.1.1', 'gold-widget-v0.1.1-x64-setup.exe', signature));
  assert.throws(() => updateManifest('0.1.1', 'gold-widget-0.1.1-arm64-setup.exe', signature));
  assert.throws(() => updateManifest('0.1.1', 'gold-widget-0.1.1-x64-setup.exe', ''));
});
