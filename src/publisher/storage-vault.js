// Publisher postage custody only. Wallet keys and private votes never enter here.
const STORE = 'swarm-publisher-postage-v1';
const AAD = new TextEncoder().encode(STORE);
const LIMIT = 8 * 1024 * 1024;
const ITERATIONS = 600000;
let key;
let generation = 0;
let database;
const hex = bytes => Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('');
export const unhex = text => {
  if (typeof text !== 'string' || text.length % 2 || !/^[0-9a-f]*$/i.test(text)) throw new Error('Invalid storage backup.');
  return Uint8Array.from(text.match(/../g) || [], pair => parseInt(pair, 16));
};
async function db() {
  if (!database) database = new Promise((resolve, reject) => {
    const request = indexedDB.open(STORE, 1);
    request.onupgradeneeded = () => request.result.createObjectStore('state');
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(new Error('Browser storage is unavailable. No storage payment was sent.'));
  });
  return database;
}
async function read() {
  const database = await db();
  return new Promise((resolve, reject) => {
    const request = database.transaction('state').objectStore('state').get('vault');
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(new Error('Cannot read the storage account.'));
  });
}
async function write(value) {
  const database = await db();
  await new Promise((resolve, reject) => {
    const tx = database.transaction('state', 'readwrite', { durability: 'strict' });
    tx.objectStore('state').put(value, 'vault');
    tx.oncomplete = resolve;
    tx.onabort = tx.onerror = () => reject(new Error('Browser storage save failed. Stop and keep your backup and any transaction hash.'));
  });
  if (await read() !== value) throw new Error('Storage readback failed. Stop and keep your backup.');
}
async function exclusive(operation) {
  if (!navigator.locks) throw new Error('This browser cannot safely coordinate storage signing between tabs.');
  return navigator.locks.request(STORE, { ifAvailable: true }, lock => {
    if (!lock) throw new Error('Another tab is using this storage account. Finish there first.');
    return operation();
  });
}
function envelope(raw) {
  if (typeof raw !== 'string' || raw.length > LIMIT * 2 + 1024) throw new Error('Storage backup is too large.');
  let value;
  try { value = JSON.parse(raw); } catch { throw new Error('Invalid encrypted storage backup.'); }
  if (value.version !== 1 || value.iterations !== ITERATIONS || !/^[0-9a-f]{32}$/.test(value.salt) ||
      !/^[0-9a-f]{24}$/.test(value.iv) || typeof value.ciphertext !== 'string' || value.ciphertext.length < 32) {
    throw new Error('Unsupported storage backup.');
  }
  return value;
}
async function derive(password, salt) {
  if (typeof password !== 'string' || password.length < 12 || password.length > 1024) {
    throw new Error('Use a storage passphrase of 12 to 1,024 characters.');
  }
  const bytes = new TextEncoder().encode(password);
  try {
    const material = await crypto.subtle.importKey('raw', bytes, 'PBKDF2', false, ['deriveKey']);
    return await crypto.subtle.deriveKey({ name: 'PBKDF2', hash: 'SHA-256', salt: unhex(salt), iterations: ITERATIONS },
      material, { name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
  } finally { bytes.fill(0); }
}
async function seal(payload, activeKey, salt) {
  const bytes = new TextEncoder().encode(JSON.stringify(payload));
  if (bytes.length > LIMIT) throw new Error('Storage history is full. Export a backup before continuing.');
  const iv = crypto.getRandomValues(new Uint8Array(12));
  try {
    const ciphertext = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: AAD }, activeKey, bytes);
    return JSON.stringify({ version: 1, iterations: ITERATIONS, salt, iv: hex(iv), ciphertext: hex(new Uint8Array(ciphertext)) });
  } finally { bytes.fill(0); }
}
async function open(raw, activeKey, bindings) {
  const e = envelope(raw);
  const decrypted = new Uint8Array(await crypto.subtle.decrypt(
    { name: 'AES-GCM', iv: unhex(e.iv), additionalData: AAD }, activeKey, unhex(e.ciphertext)));
  try {
    if (decrypted.length > LIMIT) throw new Error('Storage backup is too large.');
    let payload;
    try { payload = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(decrypted)); }
    catch { throw new Error('Invalid storage account data.'); }
    if (payload.version !== 1 || payload.network !== 10 || !/^[0-9a-f]{64}$/.test(payload.secret) ||
        bindings.storageOwner(unhex(payload.secret)) !== payload.owner || !Array.isArray(payload.batches) ||
        !Array.isArray(payload.requests) || !Number.isSafeInteger(payload.revision) || payload.revision < 0 ||
        payload.batches.some(batch => !batch || typeof batch !== 'object' || !/^0x[0-9a-f]{64}$/.test(batch.id) ||
          typeof batch.replayOnly !== 'boolean' || !batch.counters || !batch.stamps ||
          Array.isArray(batch.counters) || Array.isArray(batch.stamps)) ||
        payload.requests.some(request => !request || typeof request !== 'object' ||
          !/^[0-9a-f]{32}$/.test(request.id) || !['approve', 'create', 'topup'].includes(request.kind) ||
          !/^0x[0-9a-f]{40}$/.test(request.payer) || !/^0x[0-9a-f]{40}$/.test(request.target) ||
          !/^0x[0-9a-f]{1,64}$/.test(request.nonce) || typeof request.data !== 'string' || request.data.length > 2048 ||
          !/^0x(?:[0-9a-f]{2})+$/.test(request.data) || !request.anchor || !request.quote)) throw new Error('Invalid storage account.');
    return { payload, salt: e.salt };
  } finally { decrypted.fill(0); }
}
export function vault(bindings, backend = {read,write,exclusive}) {
  const {read, write, exclusive} = backend;
  const live = expected => { if (generation !== expected || !key) throw new Error('Storage account locked or changed.'); };
  return {
    isUnlocked() { return Boolean(key); },
    async status() { return await read() ? (key ? 'unlocked' : 'locked') : 'missing'; },
    lock() { generation++; key = undefined; },
    async create(password) {
      return exclusive(async () => {
        if (await read()) throw new Error('A storage account already exists. Unlock or restore it instead.');
        const expected = ++generation;
        const salt = hex(crypto.getRandomValues(new Uint8Array(16)));
        const nextKey = await derive(password, salt);
        const secret = crypto.getRandomValues(new Uint8Array(32));
        try {
          const payload = { version: 1, network: 10, secret: hex(secret), owner: bindings.storageOwner(secret),
            revision: 0, backupSaved: false, batches: [], requests: [] };
          if (generation !== expected) throw new Error('Storage setup cancelled.');
          const sealed = await seal(payload, nextKey, salt);
          if (generation !== expected) throw new Error('Storage setup cancelled.');
          await write(sealed);
          if (generation === expected) key = nextKey;
          return payload.owner;
        } finally { secret.fill(0); }
      });
    },
    async unlock(password) {
      const expected = ++generation;
      key = undefined;
      const raw = await read();
      if (!raw) throw new Error('Create a storage account first.');
      const nextKey = await derive(password, envelope(raw).salt);
      const { payload } = await open(raw, nextKey, bindings);
      if (generation !== expected) throw new Error('Storage unlock cancelled.');
      key = nextKey;
      return payload.owner;
    },
    async run(operation) {
      return exclusive(async () => {
        const expected = generation;
        live(expected);
        const activeKey = key;
        const { payload, salt } = await open(await read(), activeKey, bindings);
        live(expected);
        const save = async () => {
          live(expected);
          payload.revision++;
          const raw = await seal(payload, activeKey, salt);
          live(expected);
          await write(raw);
          live(expected);
        };
        return operation(payload, save, () => live(expected));
      });
    },
    async backup() { return exclusive(async () => {
      const raw = await read(); envelope(raw);
      let batches = null;
      if (key) { const expected=generation; const {payload}=await open(raw,key,bindings); live(expected); batches=payload.batches.length; }
      return { raw, batches };
    }); },
    async restore(raw, password) {
      return exclusive(async () => {
        if (await read()) throw new Error('Restore into a browser without an existing storage account. Keep the existing account and backup intact.');
        const expected = ++generation;
        key = undefined;
        const nextKey = await derive(password, envelope(raw).salt);
        const { payload, salt } = await open(raw, nextKey, bindings);
        // A backup cannot prove that its stamp counters are the latest ones.
        for (const batch of payload.batches) batch.replayOnly = true;
        for (const request of payload.requests) { request.imported = true; request.state = 'unknown'; }
        payload.backupSaved = false;
        if (generation !== expected) throw new Error('Storage restore cancelled.');
        const sealed = await seal(payload, nextKey, salt);
        if (generation !== expected) throw new Error('Storage restore cancelled.');
        await write(sealed);
        if (generation === expected) key = nextKey;
        return payload.owner;
      });
    },
  };
}
