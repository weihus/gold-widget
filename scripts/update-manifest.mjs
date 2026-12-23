import { readFile, writeFile, stat } from 'node:fs/promises';
import { basename, dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';

export function updateManifest(version, installerName, signature) {
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version)) {
    throw new Error('Expected an unprefixed release version such as 0.1.1');
  }
  if (installerName !== `gold-widget-${version}-x64-setup.exe`) {
    throw new Error('Installer filename must match the manifest version and Windows x64 target');
  }
  const signed = signature.trim();
  if (!/^[A-Za-z0-9+/]+={0,2}$/.test(signed) || signed.length < 64 || signed.length % 4 !== 0) {
    throw new Error('Expected the original .sig file produced by the Tauri signer');
  }
  const installer = {
    url: `https://github.com/weihus/gold-widget/releases/download/v${version}/${installerName}`,
    signature: signed,
  };
  return { version, platforms: { 'windows-x86_64-nsis': installer } };
}

async function main() {
  const [version, path] = process.argv.slice(2);
  if (!version || !path) throw new Error('Usage: node scripts/update-manifest.mjs <version> <installer.exe>');
  const installer = await stat(path);
  if (!installer.isFile() || installer.size === 0) throw new Error('Installer must be a non-empty file');
  const signature = await readFile(`${path}.sig`, 'utf8');
  const manifest = updateManifest(version, basename(path), signature);
  const out = join(dirname(path), 'latest.json');
  await writeFile(out, `${JSON.stringify(manifest, null, 2)}\n`, { flag: 'wx' });
  console.log(`Wrote ${out}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(error => { console.error(error.message); process.exitCode = 1; });
}
