import init, { Weeb3WorkerRuntime } from './weeb_3.js';
import peers from './peers.js';

// weeb-3 source 728ff33e79ea85b7354791b81c2c13b10a0201da + tools/weeb3/runtime.patch.
// Public data only. Uploads carry pre-signed stamps, never storage or wallet keys.
// No content execution, wallet signing or service-worker routes.
const jobs = new Map();
const queue = [];
let activeChunks = 0;
let chunkSequence = 0;
let pushing = false;
const ready = (async () => {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 30000);
  try {
    const response = await fetch(new URL('./weeb_3_bg.wasm.gz', import.meta.url), {
      signal: controller.signal, credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer'
    });
    if (!response.ok || !response.body) throw new Error('SWARM_START_FAILED');
    const bytes = await new Response(response.body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
    await init({ module_or_path: bytes });
  } finally {
    clearTimeout(timeout);
  }
  const runtime = new Weeb3WorkerRuntime();
  const started = await runtime.start({ networkId: 10 });
  if (!started.ok) throw new Error('SWARM_START_FAILED');
  const connected = await runtime.handleMessage({ type: 'WEEB3_NODE_REQUEST', networkId: 10,
    op: 'connectBootnodes', nodes: peers.map(address => ({ address, usable: true })) });
  if (!connected.ok) throw new Error('SWARM_START_FAILED');
  return runtime;
})();
ready.catch(() => self.postMessage({ fatal: true }));
function current(job) {
  if (job.cancelled) throw new Error('CANCELLED');
}
function dispatch() {
  while (activeChunks < 4 && queue.length) {
    const entry = queue.shift();
    if (entry.job.cancelled) entry.reject(new Error('CANCELLED'));
    else { activeChunks++; entry.resolve(); }
  }
}
function cancel(job) {
  job.cancelled = true;
  for (let i = queue.length - 1; i >= 0; i--) {
    if (queue[i].job === job) queue.splice(i, 1)[0].reject(new Error('CANCELLED'));
  }
  for (const requestId of job.chunks) {
    job.runtime.handleMessage({ type: 'WEEB3_NODE_REQUEST', networkId: 10,
      op: 'cancelChunk', requestId }).catch(() => {});
  }
  for (const requestId of job.pushes) {
    job.runtime.handleMessage({ type: 'WEEB3_NODE_REQUEST', networkId: 10,
      op: 'cancelPush', requestId }).catch(() => {});
  }
}
function progress(job, message) {
  if (!job.cancelled) self.postMessage({ id: job.id, progress: message });
}
async function chunk(reference, job) {
  current(job);
  await new Promise((resolve, reject) => { queue.push({ job, resolve, reject }); dispatch(); });
  let requestId;
  try {
    current(job);
    const runtime = await ready;
    current(job);
    requestId = ++chunkSequence;
    job.chunks.add(requestId);
    // Native cancellation closes this read's admission and drains its exchanges.
    // Do not free the application slot until that native call has returned.
    const response = await runtime.handleMessage({ type: 'WEEB3_NODE_REQUEST', networkId: 10,
      op: 'retrieveChunkBounded', requestId, address: reference });
    current(job);
    if (!response.ok) {
      throw new Error(response.status === 408 ? 'SWARM_READ_TIMEOUT' : 'SWARM_READ_FAILED');
    }
    const bytes = response.body;
    if (!response.ok || !(bytes instanceof Uint8Array) || bytes.length < 8 || bytes.length > 4104) {
      throw new Error('INVALID_SWARM_CHUNK');
    }
    const span = new DataView(bytes.buffer, bytes.byteOffset, 8).getBigUint64(0, true);
    if (span > 262144n) throw new Error('RESOURCE_TOO_LARGE');
    return { span: Number(span), data: bytes.subarray(8) };
  } finally {
    job.chunks.delete(requestId);
    activeChunks--;
    dispatch();
  }
}
async function read(reference, limit, job) {
  const runtime = await ready;
  job.runtime = runtime;
  current(job);
  progress(job, 'Connecting to Swarm peers…');
  const available = await runtime.handleMessage({ type: 'WEEB3_NODE_REQUEST', networkId: 10,
    op: 'connections', minimum: 1, waitMs: 30000 });
  current(job);
  if (!available.ok || available.connections < 1) throw new Error('SWARM_PEERS_UNAVAILABLE');
  progress(job, 'Reading from Swarm…');
  const root = await chunk(reference, job);
  if (root.span > limit) throw new Error('RESOURCE_TOO_LARGE');
  if (root.span <= 4096) {
    if (root.data.length !== root.span) throw new Error('INVALID_SWARM_CHUNK');
    return root.data;
  }
  const count = Math.ceil(root.span / 4096);
  if (root.data.length !== count * 32) throw new Error('INVALID_SWARM_TREE');
  const result = new Uint8Array(root.span);
  let next = 0;
  let completed = 0;
  async function leaves() {
    try {
      while (next < count) {
        current(job);
        const i = next++;
        const address = Array.from(root.data.subarray(i * 32, (i + 1) * 32),
          byte => byte.toString(16).padStart(2, '0')).join('');
        const leaf = await chunk(address, job);
        const expected = Math.min(4096, root.span - i * 4096);
        if (leaf.span !== expected || leaf.data.length !== expected) throw new Error('INVALID_SWARM_LEAF');
        result.set(leaf.data, i * 4096);
        completed++;
        progress(job, `Reading from Swarm: ${completed + 1} of ${count + 1} chunks.`);
      }
    } catch (error) {
      if (!job.cancelled) self.postMessage({ id: job.id, error: error.message });
      cancel(job);
      throw error;
    }
  }
  // Two lanes per object, four chunk calls across the entire worker.
  const outcomes = await Promise.allSettled([leaves(), leaves()]);
  const failed = outcomes.find(outcome => outcome.status === 'rejected');
  if (failed) throw failed.reason;
  current(job);
  return result;
}
async function push(data, address, stamp, job) {
  if (!(data instanceof Uint8Array) || data.length < 8 || data.length > 4104 ||
      !(stamp instanceof Uint8Array) || stamp.length !== 113 || !/^[0-9a-f]{64}$/i.test(address)) throw new Error('INVALID_SWARM_UPLOAD');
  const runtime = await ready;
  job.runtime = runtime;
  current(job);
  const requestId = ++chunkSequence;
  job.pushes.add(requestId);
  try {
    const response = await runtime.handleMessage({ type: 'WEEB3_NODE_REQUEST', networkId: 10,
      op: 'pushChunkBounded', requestId, data, stamp,
      address: Uint8Array.from(address.match(/../g), pair => parseInt(pair, 16)) });
    current(job);
    if (!response.ok) throw new Error(response.status === 408 ? 'SWARM_UPLOAD_TIMEOUT' : 'SWARM_UPLOAD_UNCONFIRMED');
    return new Uint8Array();
  } finally { job.pushes.delete(requestId); }
}
self.onmessage = async ({ data }) => {
  const { type, id, reference, limit } = data;
  if (type === 'cancel') {
    const job = jobs.get(id);
    if (job) cancel(job);
    return;
  }
  if (!['read', 'push'].includes(type) || !Number.isSafeInteger(id) || jobs.has(id)) return;
  if (jobs.size >= 8 || (type === 'push' && pushing)) { self.postMessage({ id, error: 'SWARM_READ_BUSY' }); return; }
  if (type === 'push') pushing = true;
  const job = { id, cancelled: false, chunks: new Set(), pushes: new Set(), runtime: null };
  jobs.set(id, job);
  try {
    if (type === 'read' && (!/^[0-9a-f]{64}$/i.test(reference) || !Number.isInteger(limit) || limit < 1 || limit > 262144)) {
      throw new Error('INVALID_SWARM_READ');
    }
    const body = type === 'push' ? await push(data.data, data.address, data.stamp, job) : await read(reference, limit, job);
    current(job);
    self.postMessage({ id, body }, [body.buffer]);
  } catch (error) {
    self.postMessage({ id, error: error.message });
  } finally {
    cancel(job);
    jobs.delete(id);
    if (type === 'push') pushing = false;
  }
};
