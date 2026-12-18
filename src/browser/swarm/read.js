// Data only: no service worker, wallet discovery, content execution or signing.
let worker;
let sequence = 0;
const pending = new Map();
const error = code => new Error(code);
function finish(id, body, code) {
  const request = pending.get(id);
  if (!request) return;
  pending.delete(id);
  clearInterval(request.timer);
  if (code) request.reject(error(code));
  else request.resolve(body);
}
function failedRuntime(owner) {
  if (worker !== owner) return;
  worker.terminate();
  worker = undefined;
  for (const id of [...pending.keys()]) finish(id, null, 'SWARM_READ_FAILED');
}
function status(request, message) {
  if (message !== request.status && request.isCurrent()) {
    request.status = message;
    request.onStatus(message);
  }
}
export function readSwarm(reference, limit, networkId, options) {
  if (networkId !== 10 || !/^(0x)?[0-9a-f]{64}$/i.test(reference) ||
      !Number.isInteger(limit) || limit < 1 || limit > 262144) {
    return Promise.reject(error('INVALID_SWARM_READ'));
  }
  return request('read', { reference: reference.replace(/^0x/i, '') }, limit, options);
}
export function pushSwarm(data, address, stamp, options) {
  if (!(data instanceof Uint8Array) || data.length < 8 || data.length > 4104 ||
      !(stamp instanceof Uint8Array) || stamp.length !== 113 || !/^0x[0-9a-f]{64}$/i.test(address)) {
    return Promise.reject(error('INVALID_SWARM_UPLOAD'));
  }
  return request('push', { data, address: address.slice(2), stamp }, 0, options);
}
function request(type, payload, limit, { isCurrent, onStatus }) {
  if (typeof isCurrent !== 'function' || typeof onStatus !== 'function') return Promise.reject(error('INVALID_SWARM_READ'));
  if (!isCurrent()) return Promise.reject(error('CANCELLED'));
  if (pending.size >= 8) return Promise.reject(error('SWARM_READ_BUSY'));
  if (!worker) {
    const owner = new Worker(new URL('./reader-worker.js', import.meta.url), { type: 'module' });
    worker = owner;
    owner.onerror = () => failedRuntime(owner);
    owner.onmessageerror = () => failedRuntime(owner);
    owner.onmessage = ({ data }) => {
      if (worker !== owner) return;
      if (data.fatal) { failedRuntime(owner); return; }
      const request = pending.get(data.id);
      if (!request) return;
      if (!request.isCurrent()) {
        owner.postMessage({ type: 'cancel', id: data.id });
        finish(data.id, null, 'CANCELLED');
      } else if (data.progress) {
        request.lastProgress = performance.now();
        status(request, data.progress);
      } else if (data.body instanceof Uint8Array && data.body.length <= request.limit) {
        finish(data.id, data.body);
      } else {
        const code = ['SWARM_READ_BUSY', 'SWARM_PEERS_UNAVAILABLE', 'SWARM_READ_TIMEOUT', 'SWARM_UPLOAD_TIMEOUT', 'SWARM_UPLOAD_UNCONFIRMED', 'CANCELLED'].includes(data.error)
          ? data.error : 'SWARM_READ_FAILED';
        finish(data.id, null, code);
      }
    };
  }
  const owner = worker;
  return new Promise((resolve, reject) => {
    const id = ++sequence;
    const request = { resolve, reject, limit, isCurrent, onStatus, lastProgress: performance.now() };
    request.timer = setInterval(() => {
      if (!isCurrent()) {
        owner.postMessage({ type: 'cancel', id });
        finish(id, null, 'CANCELLED');
      } else if (performance.now() - request.lastProgress >= 8000) {
        status(request, type === 'push' ? 'Upload is still in progress. Its stamps are saved; no new storage purchase is being made.' : 'Still reading from Swarm. Peers may need time to replenish bandwidth; no wallet is needed.');
      }
    }, 250);
    pending.set(id, request);
    status(request, type === 'push' ? 'Sending the saved upload to Swarm…' : 'Reading from Swarm…');
    try { owner.postMessage({ ...payload, type, id, limit }); }
    catch { finish(id, null, 'SWARM_READ_FAILED'); }
  });
}
