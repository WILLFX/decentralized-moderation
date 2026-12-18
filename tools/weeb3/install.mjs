import { readFile } from 'node:fs/promises';
import { resolve, dirname, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { writeVerifiedCheckpointFile } from '../files.mjs';

const input = resolve(process.argv[2] || '');
if (!process.argv[2]) throw new Error('BINDINGS_DIRECTORY_REQUIRED');
const output = resolve(dirname(fileURLToPath(import.meta.url)), '../../src/browser/swarm');
let wrapper = await readFile(resolve(input, 'weeb_3.js'), 'utf8');
const files = new Map();
// Retain the existing public asset paths; generated snippet hashes depend on the
// bindgen toolchain. Only these two known, static imports may be installed.
for (const [symbol, target] of [
  ['get_provider_js', 'snippets/web3-0742d85b024bb6f5/inline0.js'],
  ['hlsConfig', 'snippets/weeb_3-03f860286800ffdb/static/hls_loader.js'],
]) {
  const matches = [...wrapper.matchAll(/^import \{ (\w+) \} from '(\.\/snippets\/[^']+)';$/gm)]
    .filter(match => match[1] === symbol);
  if (matches.length !== 1) throw new Error('UNEXPECTED_RUNTIME_IMPORT');
  const source = resolve(input, matches[0][2]);
  if (!source.startsWith(input + sep)) throw new Error('UNSAFE_RUNTIME_IMPORT');
  files.set(target, await readFile(source));
  wrapper = wrapper.replace(matches[0][0], `import { ${symbol} } from './${target}';`);
}
files.set('weeb_3.js', Buffer.from(wrapper));
files.set('weeb_3_bg.wasm', await readFile(resolve(input, 'weeb_3_bg.wasm')));
if (!WebAssembly.validate(files.get('weeb_3_bg.wasm'))) throw new Error('INVALID_RUNTIME_WASM');
for (const [name, bytes] of files) await writeVerifiedCheckpointFile(resolve(output, name), bytes);
console.log('Installed the pinned runtime with bounded, cancellable chunk reads.');
