import { readBoundedFileBytes, writeVerifiedCheckpointFile } from './files.mjs';
import { mkdir, readdir, lstat, unlink } from 'node:fs/promises';
import { resolve, join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { gzipSync, gunzipSync } from 'node:zlib';
import { createCollectionTar } from './collections.mjs';

export const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const roles = Object.freeze(['moderator', 'publisher', 'search']);
const titles = Object.freeze({ search: 'Swarm Search', publisher: 'Swarm Publish', moderator: 'Swarm Review' });
const swarmAssets = ['read.js', 'reader-worker.js', 'peers.js', 'weeb_3.js', 'weeb_3_bg.wasm.gz', 'LICENSE',
  'snippets/web3-0742d85b024bb6f5/inline0.js', 'snippets/weeb_3-03f860286800ffdb/static/hls_loader.js']
  .map(name => `swarm/${name}`);
export function assetsFor(role = 'moderator') {
  if (!roles.includes(role)) throw new Error('INVALID_SITE_ROLE');
  return Object.freeze(['index.html', 'MODERATION_GUIDELINES.md',
    `swarm_${role}.js`, `swarm_${role}_bg.wasm.gz`, ...swarmAssets,
    ...(role === 'publisher' ? ['storage.js', 'storage-vault.js'] : [])]);
}
export const assets = assetsFor();
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const fail = code => { throw new Error(code); };
const maxAssetBytes = 8 * 1024 * 1024;
export function staticDirectory(role = 'moderator') {
  assetsFor(role);
  return join(root, 'static', role);
}
export const bindingsDirectory = (target, role = 'moderator') => {
  assetsFor(role);
  return resolve(target || join(root, 'target'), 'web-bindings', role);
};

async function safeRead(base, name) {
  let path = base;
  for (const segment of name.split('/')) {
    path = join(path, segment);
    if ((await lstat(path)).isSymbolicLink()) fail('UNSAFE_PUBLIC_ASSET');
  }
  const stat = await lstat(path);
  if (!stat.isFile() || stat.size > maxAssetBytes) fail('PUBLIC_ASSET_SIZE_LIMIT');
  const bytes = await readBoundedFileBytes(path, maxAssetBytes);
  if (bytes.length > maxAssetBytes) fail('PUBLIC_ASSET_SIZE_LIMIT');
  return bytes;
}

async function walk(base, prefix = '') {
  const names = [];
  for (const item of await readdir(join(base, prefix), { withFileTypes: true })) {
    if (item.isSymbolicLink()) fail('UNSAFE_PUBLIC_ASSET');
    const name = prefix + item.name;
    if (item.isDirectory()) names.push(...await walk(base, name + '/'));
    else if (item.isFile()) names.push(name);
    else fail('UNSAFE_PUBLIC_ASSET');
  }
  return names.sort();
}

export async function verifySearchVocabulary(wasm) {
  const source = join(root, 'src', 'search', 'vocabulary');
  const vocabulary = await safeRead(source, 'v1.json');
  const pin = (await safeRead(source, 'v1.sha256')).toString('ascii').trim();
  if (!vocabulary.length || hash(vocabulary) !== pin || !wasm.includes(vocabulary))
    fail('SEARCH_VOCABULARY_MISMATCH');
}

export async function collect(base, role = 'moderator') {
  const assets = assetsFor(role);
  base ??= staticDirectory(role);
  const stat = await lstat(base);
  if (stat.isSymbolicLink() || !stat.isDirectory()) fail('UNSAFE_PUBLIC_ASSET');
  const expected = [...assets, 'asset-hashes.json'].sort();
  if (JSON.stringify(await walk(base)) !== JSON.stringify(expected)) fail('PUBLIC_ASSET_ALLOWLIST_MISMATCH');
  const rawManifest = await safeRead(base, 'asset-hashes.json');
  if (rawManifest.length > 4096) fail('INVALID_MANIFEST');
  const manifest = JSON.parse(rawManifest.toString('utf8'));
  if (!manifest || Array.isArray(manifest) || JSON.stringify(Object.keys(manifest).sort()) !== JSON.stringify([...assets].sort())) fail('INVALID_MANIFEST');
  const entries = [];
  let total = 0;
  for (const name of assets) {
    const bytes = await safeRead(base, name);
    if (hash(bytes) !== manifest[name]) fail('ASSET_HASH_MISMATCH');
    total += bytes.length;
    if (total > 16 * 1024 * 1024) fail('PUBLIC_COLLECTION_SIZE_LIMIT');
    if (name.endsWith('.wasm.gz')) {
      let wasm;
      try { wasm = gunzipSync(bytes, { maxOutputLength: maxAssetBytes }); }
      catch { fail('INVALID_WASM_GZIP'); }
      if (!WebAssembly.validate(wasm)) fail('INVALID_WASM');
      // A release can be collected from static/ without invoking packagePreview.
      // Archived snapshots retain their own historical asset hashes.
      if (name === 'swarm_search_bg.wasm.gz' && resolve(base) === staticDirectory('search'))
        await verifySearchVocabulary(wasm);
      if (WebAssembly.Module.exports(new WebAssembly.Module(wasm)).some(item =>
        /^(?:(?:encrypt_test|decrypt_test|encrypt_recovery_for_test|decrypt_recovery_for_test)$|(?:__wbg_)?lifecyclevault(?:_|$))/u.test(item.name))) {
        fail('TEST_HARNESS_IN_PUBLIC_COLLECTION');
      }
    }
    entries.push({ name, bytes, sha256: hash(bytes) });
  }
  entries.push({ name: 'asset-hashes.json', bytes: rawManifest, sha256: hash(rawManifest) });
  return { role: `${role}-rust-preview`, entries, tar: createCollectionTar(entries) };
}

export function renderBootstrap(role, source) {
  assetsFor(role);
  if (typeof source !== 'string') fail('INVALID_PAGE_SOURCE');
  return source.replaceAll('__ROLE__', role).replaceAll('__TITLE__', titles[role]);
}

// Expand fixed shared sections in place; the role stylesheet owns rule order.
export function renderStyles(css, common) {
  if (typeof css !== 'string' || typeof common !== 'string') fail('INVALID_PAGE_SOURCE');
  const parts = common.replace(/\r\n?/g, '\n').split(/^\/\* @shared ([a-z-]+) \*\/\n/m);
  if (parts[0].trim() || parts.length < 3) fail('INVALID_SHARED_STYLES');
  const blocks = new Map();
  for (let i = 1; i < parts.length; i += 2) {
    if (blocks.has(parts[i])) fail('DUPLICATE_SHARED_STYLE');
    blocks.set(parts[i], parts[i + 1].replace(/\n$/, ''));
  }
  return css.replace(/\r\n?/g, '\n').replace(/\/\* @shared ([a-z-]+) \*\//g,
    (_, name) => blocks.get(name) ?? fail('UNKNOWN_SHARED_STYLE'));
}

// Keep editable source files separate; ship the role's rendered contents inline under CSP hashes.
export function renderPage(role, { html, css, bootstrap, view }) {
  assetsFor(role);
  for (const value of [html, css, bootstrap]) if (typeof value !== 'string') fail('INVALID_PAGE_SOURCE');
  html = html.replace(/\r\n?/g, '\n');
  css = css.replace(/\r\n?/g, '\n');
  bootstrap = bootstrap.replace(/\r\n?/g, '\n');
  if (/<\/style/i.test(css) || /<\/script/i.test(bootstrap)) fail('UNSAFE_INLINE_SOURCE');
  const styleMarker = '<link rel="stylesheet" href="./style.css">';
  const scriptMarker = '<script type="module" src="./loader.js"></script>';
  if (html.split(styleMarker).length !== 2 || html.split(scriptMarker).length !== 2) fail('PAGE_ENTRY_MISMATCH');
  if (role !== 'search') {
    if (typeof view !== 'string' || !html.includes('<main id="app">')) fail('PAGE_SHELL_MISSING');
    html = html.replace(/<main id="app">[\s\S]*?<\/main>/,
      () => `<main id="app">${view.replace(/\r\n?/g, '\n')}</main>`);
  }
  html = html.replace(/\s*<p id="boot"[^>]*>[\s\S]*?<\/p>/, '');
  // Rust decides whether saved-history attention is needed after it reads storage.
  if (role === 'publisher') html = html.replace('<p id="history-attention"', '<p hidden id="history-attention"');
  const label = titles[role];
  html = html.replace(/<main([^>]*)>/, (_, attributes) =>
    `<p id="boot" role="status">Starting ${label}…</p><button id="boot-retry" type="button" hidden>Reload</button><main${attributes} inert aria-busy="true">`);
  html = html.replace(styleMarker, () => `<style id="app-style">${css}</style>`)
    .replace(scriptMarker, () => `<script id="app-bootstrap" type="module">${bootstrap}</script>`);
  const policy = html.match(/<meta http-equiv="Content-Security-Policy" content="([^"]+)">/);
  if (!policy || !policy[1].includes("script-src 'self' 'wasm-unsafe-eval'") || !policy[1].includes("style-src 'self'")) fail('PAGE_CSP_MISSING');
  const digest = value => `'sha256-${createHash('sha256').update(value).digest('base64')}'`;
  const csp = policy[1].replace("script-src 'self' 'wasm-unsafe-eval'", `script-src 'self' 'wasm-unsafe-eval' ${digest(bootstrap)}`)
    .replace("style-src 'self'", `style-src 'self' ${digest(css)}`);
  return Buffer.from(html.replace(policy[0], `<meta http-equiv="Content-Security-Policy" content="${csp}">`));
}

export async function packagePreview(role = 'moderator') {
  const assets = assetsFor(role);
  const destination = staticDirectory(role);
  await mkdir(destination, { recursive: true });
  const source = join(root, 'src', role);
  const html = await renderPage(role, {
    html: (await safeRead(source, 'index.html')).toString('utf8'),
    css: renderStyles((await safeRead(source, 'style.css')).toString('utf8'),
      (await safeRead(join(root, 'src', 'browser'), 'common.css')).toString('utf8')),
    bootstrap: renderBootstrap(role, (await safeRead(join(root, 'src', 'browser'), 'loader.js')).toString('utf8')),
    view: role === 'search' ? undefined : (await safeRead(join(root, 'src', role), 'view.html')).toString('utf8'),
  });
  const manifest = {};
  const bindings = bindingsDirectory(process.env.CARGO_TARGET_DIR, role);
  // Refuse stale Search bindings before replacing any preview assets.
  if (role === 'search') await verifySearchVocabulary(await safeRead(bindings, 'swarm_search_bg.wasm'));
  for (const name of assets) {
    let bytes;
    if (name === 'index.html') bytes = html;
    else if (name === 'storage.js' || name === 'storage-vault.js') bytes = await safeRead(source, name);
    else if (name === 'swarm/weeb_3_bg.wasm.gz') bytes = gzipSync(
      await safeRead(join(root, 'src', 'browser'), 'swarm/weeb_3_bg.wasm'), { level: 9 });
    else if (name.startsWith('swarm/')) bytes = await safeRead(join(root, 'src', 'browser'), name);
    else if (name === 'MODERATION_GUIDELINES.md') bytes = await safeRead(root, name);
    else if (name.endsWith('.wasm.gz')) bytes = gzipSync(await safeRead(bindings, name.slice(0, -3)), { level: 9 });
    else bytes = await safeRead(name.endsWith('.js') ? bindings : source, name);
    await mkdir(dirname(join(destination, name)), { recursive: true });
    await writeVerifiedCheckpointFile(join(destination, name), bytes);
    manifest[name] = hash(bytes);
  }
  await writeVerifiedCheckpointFile(join(destination, 'asset-hashes.json'), JSON.stringify(manifest, null, 2) + '\n');
  // Migrate an existing generated folder without removing unrelated files.
  const legacyWasm = join(destination, `swarm_${role}_bg.wasm`);
  const legacy = await lstat(legacyWasm).catch(error => {
    if (error.code !== 'ENOENT') throw error;
  });
  if (legacy) {
    if (!legacy.isFile()) fail('UNSAFE_PUBLIC_ASSET');
    await unlink(legacyWasm);
  }
  const collection = await collect(destination, role);
  console.log(`Packaged ${collection.entries.length} public assets; Wasm validates. No profile or recovery file is included.`);
}

// Keep a complete, Git-visible build beside the public documentation.
export async function snapshot(role) {
  const collection = await collect(staticDirectory(role), role);
  const destination = join(root, 'docs', 'sites', role);
  await mkdir(destination, { recursive: true });
  for (const { name, bytes } of collection.entries) {
    await mkdir(dirname(join(destination, name)), { recursive: true });
    await writeVerifiedCheckpointFile(join(destination, name), bytes);
  }
  await collect(destination, role);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  (args.length > 1 ? Promise.reject(new Error('ONE_SITE_ROLE_REQUIRED')) : packagePreview(args[0] ?? 'moderator'))
    .catch(error => { console.error(error.message); process.exitCode = 1; });
}
