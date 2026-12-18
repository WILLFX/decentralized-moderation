// Bootstrap only. The existing Rust application owns all participant workflows.
import { readSwarm } from './swarm/read.js';
Object.defineProperty(globalThis, 'swarmReadBytes', { value: readSwarm });
const page = document.documentElement;
page.dataset.bootState = 'loading';
performance.mark('swarm-bootstrap-start');
const retry = document.getElementById('boot-retry');
retry?.addEventListener('click', () => location.reload());
try {
  // Start both transfers together; the wrapper must not delay the Wasm request.
  const [bindings, response] = await Promise.all([
    import('./swarm___ROLE__.js'),
    fetch(new URL('./swarm___ROLE___bg.wasm.gz', document.baseURI)),
  ]);
  if (!response.ok) throw new Error('APPLICATION_ASSET_UNAVAILABLE');
  performance.mark('swarm-assets-received');
  const decoded = response.body.pipeThrough(new DecompressionStream('gzip'));
  const wasm = new Response(decoded, { headers: { 'Content-Type': 'application/wasm' } });
  await bindings.default({ module_or_path: wasm });
  if ('__ROLE__' === 'publisher') {
    const { install } = await import('./storage.js');
    await install(bindings);
  }
  const main = document.querySelector('main');
  main.removeAttribute('inert');
  main.removeAttribute('aria-busy');
  document.getElementById('boot')?.remove();
  retry?.remove();
  page.dataset.bootState = 'ready';
  performance.mark('swarm-ready');
} catch (error) {
  page.dataset.bootState = 'error';
  const boot = document.getElementById('boot');
  const unsafeContext = String(error?.message ?? error) === 'UNSAFE_APPLICATION_CONTEXT';
  if (boot) boot.textContent = unsafeContext
    ? '__TITLE__ requires a secure browser context with a non-opaque origin. Keep your recovery files and existing browser data.'
    : '__TITLE__ could not start. Reload to try again.';
  if (retry) retry.hidden = unsafeContext;
  console.error('Application startup failed', error);
}
