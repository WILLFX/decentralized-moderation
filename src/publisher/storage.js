import { vault, unhex } from './storage-vault.js';

const CHAIN = '0xaa36a7'; // Sepolia, Swarm testnet storage chain.
const RPC = 'https://ethereum-sepolia-rpc.publicnode.com';
const POSTAGE = '0xcdfdc3752caaa826fe62531e0000c40546ec56a6';
const TOKEN = '0x543ddb01ba47acb11de34891cd86b675f04840db';
const BUCKET = 16;
const hex = bytes => Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('');
const word = value => {
  const n = BigInt(value);
  if (n < 0n || n >= 1n << 256n) throw new Error('Invalid storage amount.');
  return n.toString(16).padStart(64, '0');
};
const address = value => {
  if (typeof value !== 'string' || !/^0x[0-9a-f]{40}$/i.test(value)) throw new Error('Invalid storage address.');
  return value.toLowerCase();
};
const hash = value => {
  if (typeof value !== 'string' || !/^0x[0-9a-f]{64}$/i.test(value)) throw new Error('Invalid storage transaction or reference.');
  return value.toLowerCase();
};
const quantity = value => {
  if (typeof value !== 'string' || !/^0x[0-9a-f]{1,64}$/i.test(value)) throw new Error('Invalid storage-chain quantity.');
  return BigInt(value);
};
const abiAddress = value => {
  if (!/^0{24}[0-9a-f]{40}$/i.test(value)) throw new Error('Invalid storage-chain address.');
  return '0x' + value.slice(24).toLowerCase();
};
const words = (value, count) => {
  if (typeof value !== 'string' || !new RegExp(`^0x[0-9a-f]{${count * 64}}$`, 'i').test(value)) throw new Error('Invalid storage contract response.');
  return value.slice(2).match(/.{64}/g);
};
const amount = (raw, decimals) => {
  const text = BigInt(raw).toString().padStart(decimals + 1, '0');
  return decimals ? `${text.slice(0, -decimals)}.${text.slice(-decimals)}` : text;
};
let rpcSequence = 0;
async function rpc(method, params) {
  const id = ++rpcSequence;
  const response = await fetch(RPC, { method: 'POST', credentials: 'omit', redirect: 'error', cache: 'no-store',
    referrerPolicy: 'no-referrer', signal: AbortSignal.timeout(15000), headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id, method, params }) });
  if (!response.ok || !response.body) throw new Error('Storage chain is unavailable. Retry without sending another payment.');
  const reader = response.body.getReader();
  const chunks = [];
  let length = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      length += value.length;
      if (length > 1024 * 1024) throw new Error('Storage response exceeded its limit.');
      chunks.push(value);
    }
  } finally { await reader.cancel(); }
  const bytes = new Uint8Array(length);
  let offset = 0;
  for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.length; }
  let body;
  try { body = JSON.parse(new TextDecoder().decode(bytes)); } catch { throw new Error('Storage chain returned an invalid response.'); }
  if (body.jsonrpc !== '2.0' || body.id !== id || body.error || !('result' in body)) throw new Error('Storage chain read failed.');
  return body.result;
}

export async function install(bindings, isolated) {
  const custody = vault(bindings, isolated?.postage);
  let quote;
  let busy = false;
  let volatileRequest;
  let backupDownloaded = false;
  let quoteTimer;
  let paymentTimer;
  let paymentWatch;
  let paymentAttempts = 0;
  let feedback = 'status';
  let uploadState = { action: 'wait', reason: 'Checking saved storage…', target: 'postage-status' };
  let checkedFile;
  let checkedReference;
  let uploadedFile;
  let description;
  const waiting = {action:'wait', reason:'Checking postage for this description…'};
  let descriptionState = waiting;
  const notify = () => document.dispatchEvent(new Event('publisher-storage-state'));
  Object.defineProperty(globalThis, 'swarmDescriptionState', {value(reference, bytes, retry) {
    if (reference !== description?.reference || (reference && retry !== description.retry)) {
      description = reference ? {reference, bytes, retry} : undefined;
      descriptionState = waiting;
      ++stateRead;
      queueMicrotask(refreshUploadState);
    }
    if (!description || busy) return waiting;
    return descriptionState.previous && descriptionState.action !== "verify" && !description.retry ? {...descriptionState,action:"previous"} : descriptionState;
  }});
  let walletVersion = 0;
  let checkingStorage;
  let transferring = false;
  let checkedUntil = 0;
  let stateRead = 0;
  let retryFile;
  function storageSetup(backedUp, reason) {
    if (!backedUp) return element('saved').disabled
      ? { action: 'setup', reason: 'Download your encrypted storage backup. Save the draft and original file separately.', target: 'postage-backup' }
      : { action: 'setup', reason: 'Check that the backup is saved before confirming. You can download it again.', target: 'postage-saved' };
    if (quote && Date.now()-quote.created < 60000 && !element('authorization').disabled && !element('pay').disabled)
      return { action:'setup', reason:'Check the Sepolia amount and gas before authorizing.', target:'postage-pay' };
    return {action:'setup', reason, target:isolated && !isolated.onSepolia() ? 'postage-wallet' : 'postage-quote'};
  }
  let refreshTimer;
  const selectedFile = () => document.getElementById('contentfile').files?.[0];
  const browserRoute = () => document.getElementById('content-upload-actions').dataset.browserStorage === 'true'
    && !document.getElementById('file-route').hidden;
  const publishState = value => {
    if (value.action === 'uploaded' && uploadState.action !== 'uploaded') document.getElementById('content-storage-inline').open = false;
    uploadState = value;
    document.dispatchEvent(new Event('publisher-storage-state'));
  };
  // Let an in-progress read release the custody lock before starting a write.
  function refreshUploadState() {
    if (busy || transferring) return;
    const previous = checkingStorage;
    const generation = ++stateRead;
    checkingStorage = Promise.resolve(previous).then(() => {
      if (generation === stateRead && !busy && !transferring) return inspectStorage();
    });
    return checkingStorage;
  }
  async function inspectStorage() {
    const read = ++stateRead;
    clearTimeout(refreshTimer);
    const file = selectedFile();
    checkedFile = undefined;
    checkedReference = undefined;
    checkedUntil = 0;
    const target = description;
    const hasFile = Boolean(!target && file && browserRoute());
    if (target) { descriptionState = waiting; notify(); }
    if (hasFile && file!==uploadedFile) publishState({ action: 'wait', reason: 'Checking storage for this file. No content is being sent…', target: 'postage-status' });
    const current = () => target === description && read === stateRead && file === selectedFile() && (!hasFile || browserRoute());
    let next, bytes, reference;
    let backedUp = false;
    try {
      if (isolated && hasFile && file.size === 0) {
        publishState({ action: 'invalid', reason: 'Choose a non-empty file. This viewer cannot verify an empty upload.', target: 'contentfile' });
        return;
      }
      if (hasFile && file.size > 262144) {
        publishState({ action: 'invalid', reason: 'This file exceeds the 256 KiB browser-upload limit. Use an existing reference for larger content.', target: 'contentfile' });
        return;
      }
      const status = await custody.status();
      if (!current()) return;
      if (status === 'unlocked' && hasFile) {
        bytes = new Uint8Array(await file.arrayBuffer());
        if (!current()) return;
        reference = bindings.storageChunks(bytes).at(-1)[0];
      }
      element('create').hidden = status !== 'missing';
      element('password-section').hidden = status === 'unlocked';
      element('unlock').hidden = status !== 'locked';
      element('lock').hidden = status !== 'unlocked';
      element('backup').hidden = status === 'missing';
      element('saved').closest('label').hidden = status !== 'unlocked';
      panel.querySelector('.storage-funding').hidden = status !== 'unlocked';
      element('check').closest('details').hidden = status !== 'unlocked';
      if (isolated) element('return').hidden = true;
      else if (element('return').parentElement.id !== 'review-wallet-slot') element('return').hidden = status !== 'unlocked';
      element('restore').closest('details').hidden = status !== 'missing';
      panel.dataset.custody = status;
      const review = document.querySelector('#review-storage > summary');
      review.textContent = status === 'locked' ? 'Unlock storage to publish the description'
        : status === 'missing' ? 'Set up storage for the description' : 'Publishing storage · unlocked';
      if (status !== 'unlocked') element('account-details').open = true;
      if (status === 'missing') next = { action: 'setup', reason: 'Choose a storage passphrase or use your encrypted storage backup. Creating an account is free.', target: 'postage-password' };
      else if (status === 'locked') next = { action: 'unlock', reason: 'Unlock storage with your storage passphrase. MetaMask cannot unlock it.', target: 'postage-password' };
      else next = await custody.run(async state => {
        if (target) target.previous = Boolean(state.uploads?.[target.reference]);
        element('saved').disabled = !backupDownloaded && state.backupExported !== true; element('backup-ack').disabled = element('saved').disabled;
        element('backup').textContent = state.batches.length ? 'Save updated storage backup' : 'Save encrypted storage backup';
        const hasBatch = state.batches.length > 0;
        element('manage-new').parentElement.hidden = !hasBatch;
        const funding = panel.querySelector('.storage-funding');
        // Existing credit does not require another wallet request.
        if (funding.dataset.hasBatch !== String(hasBatch)) {
          funding.open = !hasBatch && state.backupSaved;
          funding.dataset.hasBatch = String(hasBatch);
        }
        element('credit-label').textContent = hasBatch ? 'Manage storage credit · Sepolia' : 'Storage credit · Sepolia';
        element('backup-kind').textContent = hasBatch
          ? 'I saved my storage key and can recover its passphrase. Download a fresh copy after changes.'
          : 'I saved the downloaded backup and can recover its passphrase.';
        const quoteHost = element(hasBatch ? 'manage-new' : 'new-slot');
        if (element('quote').parentElement !== quoteHost) quoteHost.append(element('quote'));
        const request = pending(state);
        if (request || volatileRequest) {
          if (request) watchPayment(request);
          funding.open = true;
          element('check').closest('details').open = true;
          return { action: 'payment', reason: request?.hash ? (paymentAttempts >= 12 ? 'Confirmation still unknown. Check storage payment.' : 'Storage payment submitted. Checking confirmation automatically. No second payment will be sent.') : 'Storage payment outcome is uncertain. Check its saved request before continuing.', target: 'postage-check' };
        }
        clearTimeout(paymentTimer);
        backedUp = state.backupSaved && element('saved').checked;
        // Recovery reads need neither a live batch nor a fresh allocation.
        if (reference && state.uploads?.[reference] && file !== retryFile) {
          return {action:'verify', reason:'Check the earlier upload first. Reading it uses no new postage.', target:'postage-status'};
        }
        if (!state.batches.length) return storageSetup(backedUp, 'No prepaid storage batch is saved. Review storage costs before uploading.');
        return null;
      });
      if (!current()) return;
      element('next').textContent = next?.reason || 'Storage unlocked. Each upload checks available postage before sending.';
      if (target) {
        if (target.previous && !target.retry && next?.action !== 'payment') next = {action:'verify',reason:'Check your earlier upload.'};
        if (!next) {
          const previous = await upload(target.bytes, target.reference, true, undefined, 'description');
          if (!current()) return;
          next = {action:previous[0] ? 'verify':'upload', reason:'Prepaid storage checked for these bytes.'};
        }
        if (target.previous && next.action !== 'upload') next.previous = true;
        descriptionState = next;
        notify();
        return;
      }
      if (!hasFile) return;
      if (file === uploadedFile && document.getElementById('reference').value && current()) {
        publishState({ action: 'uploaded', reason: 'Uploaded to Swarm. Exact bytes were read back and verified.', target: 'postage-status' });
        return;
      }
      if ((!next || next.action === 'verify') && reference && current()) {
        const retry = file === retryFile;
        if (!next) {
          const result = await upload(bytes, reference, true, undefined, 'file', retry);
          next = result[0] && !retry
            ? { action: 'verify', reason: 'An earlier upload of these bytes is saved. Check its readback before sending again.', target:'postage-status' }
            : retry
              ? { action:'retry', reason:'Readback was unavailable. Retry only if you want to send these same bytes again.', target:'postage-status' }
              : { action:'upload', reason:'Storage is ready for this file. Upload publishes it publicly using prepaid storage.', target:'postage-status' };
        }
        if (!current() || !custody.isUnlocked()) return;
        checkedFile = file;
        checkedReference = reference;
        checkedUntil = Date.now() + 60000;
        refreshTimer = setTimeout(() => { if (!document.hidden && !busy) void refreshUploadState(); }, 45000);
      }
    } catch (error) {
      const setup = ['STORAGE_BATCH_EXPIRED', 'STORAGE_BATCH_REQUIRED'].includes(error?.code);
      next = error?.code === 'STORAGE_PAYMENT_REQUIRED'
        ? { action: 'payment', reason: 'A storage payment needs checking before continuing. Do not buy again while it is unresolved.', target: 'postage-check' }
        : setup ? storageSetup(backedUp, String(error.message))
          : { action:'retry-check', reason:'Could not verify storage for this upload. No content was sent by this check; retry without buying storage again.', target:'postage-status' };
    }
    if (current() && next) {
      element('next').textContent = next.reason;
      if (target) {
        descriptionState = {...next, previous:target.previous};
        notify();
      }
      if (hasFile) {
        publishState(next);
      }
    }
  }
  Object.defineProperty(globalThis, 'swarmStorageState', { value: () => {
    if (busy) return { action: 'wait', reason: 'Finish the current storage action first. Your file is kept.', target: 'postage-status' };
    if (['upload', 'retry', 'verify'].includes(uploadState.action) && (!custody.isUnlocked() || checkedFile !== selectedFile() || Date.now() >= checkedUntil)) {
      return { action: 'retry-check', reason: 'Storage readiness needs a fresh check. No content will be sent by the check.', target: 'postage-status' };
    }
    return uploadState;
  } });
  Object.defineProperty(globalThis, 'swarmStorageAction', { value: () => {
    const action = description ? descriptionState : globalThis.swarmStorageState();
    if (action.action === 'retry-check') { void refreshUploadState(); return; }
    if (action.action === 'payment' && !description) {
      void perform(async () => {
        let id;
        await custody.run(async state => { id = pending(state)?.id || volatileRequest?.id; requests(state); if (id) element('request').value = id; });
        await reconcile(id || null);
      }, 'check'); return;
    }
    const details = document.getElementById(description ? 'review-storage' : 'content-storage-inline');
    details.hidden = false;
    details.open = true;
    const target = document.getElementById(action.target) || element('status');
    for (let parent = target.parentElement; parent; parent = parent.parentElement) {
      if (parent.tagName === 'DETAILS') parent.open = true;
    }
    if (!target.matches('input,button,select,a,textarea,[tabindex]')) target.tabIndex = -1;
    target.focus();
  } });
  const element = id => document.getElementById(`postage-${id}`);
  const tell = message => { element(feedback).textContent = message; };
  function invalidateQuote() {
    clearTimeout(quoteTimer);
    quote = undefined;
    element('pay').disabled = true;
    element('authorization').disabled = true;
    if (uploadState.target === 'postage-pay' || descriptionState.target === 'postage-pay') {
      if (description) { descriptionState = waiting; notify(); }
      else publishState({action:'wait', reason:'Checking storage requirements…', target:'postage-status'});
    }
    void refreshUploadState();
  }
  function expireQuote() {
    if (busy || !quote || Date.now() - quote.created < 60000) return;
    invalidateQuote();
    element('pay').textContent = 'Storage quote expired';
    element('checkout-status').textContent = 'This quote expired. Refresh the storage cost before authorizing anything.';
  }
  function watchPayment(request) {
    if (!request || (!request.hash && !(volatileRequest?.id === request.id && volatileRequest.hash))) return;
    if (paymentWatch !== request.id) { paymentWatch = request.id; paymentAttempts = 0; }
    clearTimeout(paymentTimer);
    if (paymentAttempts >= 12) {
      element('checkout-status').textContent = 'Automatic checks stopped. Use Check storage payment before paying again.';
      return;
    }
    paymentTimer = setTimeout(async () => {
      if (busy || transferring || document.hidden || !custody.isUnlocked()) return;
      busy = true;
      paymentAttempts++;
      feedback = 'checkout-status';
      try { await reconcile(request.id); } catch { element('checkout-status').textContent = 'Storage payment is still pending or could not be verified. No second payment will be sent.'; }
      busy = false;
      await refreshUploadState();
    }, 5000);
  }
  const encode = (op, first = '', second = '') => bindings.storageCall(op, first, second);
  const matchesBatch = (fields, owner) =>
    fields.join('').toLowerCase() === bindings.storageTerms(word(address(owner)));
  function intentData(kind, q) {
    if (!/^(0|[1-9][0-9]{0,77})$/.test(q.total) || !/^(0|[1-9][0-9]{0,77})$/.test(q.initial))
      throw new Error('Invalid saved storage amount.');
    const intent = (subject, nonce = '') => bindings.storageIntent(kind, subject, q.initial, q.total, nonce);
    if (kind === 'approve') return intent(word(POSTAGE));
    if (kind !== q.kind) throw new Error('Invalid saved storage action.');
    if (kind === 'topup') return intent(hash(q.batch).slice(2));
    if (kind !== 'create' || !/^[0-9a-f]{64}$/.test(q.nonce)) throw new Error('Invalid saved storage purchase.');
    return intent(word(address(q.owner)), q.nonce);
  }
  const call = async (pin, target, data, count = 1) => words(
    await rpc('eth_call', [{ to: target, data }, pin]), count);
  async function funding(pin, days) {
    const [price] = await call(pin, POSTAGE, encode('price'));
    const [minimum] = await call(pin, POSTAGE, encode('minimum'));
    const [initial, total, daily] = bindings.storageFunding(price, minimum, days).map(BigInt);
    if (initial <= 0n) throw new Error('Storage price is unavailable.');
    return { initial, total, daily };
  }
  async function needsApproval(pin, payer, total) {
    const [allowance] = await call(pin, TOKEN, encode('allowance', word(payer), word(POSTAGE)));
    return BigInt('0x' + allowance) < total;
  }
  async function source() {
    if (BigInt(await rpc('eth_chainId', [])) !== BigInt(CHAIN)) throw new Error('Wrong storage chain.');
    const raw = await rpc('eth_getBlockByNumber', ['latest', false]);
    const block = { number: raw?.number, hash: raw?.hash, timestamp: raw?.timestamp };
    hash(block.hash);
    quantity(block.number);
    if (Math.abs(Date.now() / 1000 - Number(quantity(block.timestamp))) > 120) throw new Error('Storage chain evidence is stale.');
    return { block, pin: { blockHash: block.hash, requireCanonical: true } };
  }
  async function identity(pin) {
    const [token] = await call(pin, POSTAGE, encode('token'));
    if (abiAddress(token) !== TOKEN) throw new Error('Storage token linkage changed.');
    const result = [];
    for (const target of [POSTAGE, TOKEN]) {
      const code = await rpc('eth_getCode', [target, pin]);
      if (!/^0x(?:[0-9a-f]{2})+$/i.test(code)) throw new Error('Storage contract code is unavailable.');
      result.push(bindings.storageHash(unhex(code.slice(2))));
    }
    return result;
  }
  async function wallet() {
    if (isolated && !isolated.onSepolia()) throw Error('Connect MetaMask on Sepolia to check storage costs. No payment requested.');
    const provider = bindings.storageProvider();
    if (BigInt(await provider.request({ method: 'eth_chainId' })) !== BigInt(CHAIN)) throw new Error('Use the selected wallet on Sepolia for storage payments.');
    const accounts = await provider.request({ method: 'eth_accounts' });
    if (!accounts?.length) throw new Error('Connect your selected wallet for storage payments.');
    if (bindings.storageProvider() !== provider || BigInt(await provider.request({ method: 'eth_chainId' })) !== BigInt(CHAIN)) throw new Error('Wallet context changed. Review the storage action again.');
    return { provider, payer: address(accounts[0]) };
  }
  async function batchState(batch, owner, pin) {
    hash(batch.id);
    const fields = await call(pin, POSTAGE, encode('batch', batch.id.slice(2)), 6);
    if (abiAddress(fields[0]) === '0x' + '0'.repeat(40)) {
      const expired = new Error('Storage batch expired. Review a new storage purchase.');
      expired.code = 'STORAGE_BATCH_EXPIRED';
      throw expired;
    }
    if (!matchesBatch(fields.slice(0, 4), owner)) {
      throw new Error('Storage batch is expired or does not match this storage account.');
    }
    const [remaining] = await call(pin, POSTAGE, encode('remaining', batch.id.slice(2)));
    if (BigInt('0x' + remaining) === 0n) {
      const expired = new Error('Storage batch expired. Review a new storage purchase.');
      expired.code = 'STORAGE_BATCH_EXPIRED';
      throw expired;
    }
    return BigInt('0x' + remaining);
  }
  const pending = state => state.requests.find(request => ['prepared', 'unknown', 'sent'].includes(request.state));
  function requests(state) {
    const select = element('request');
    const selected = select.value;
    select.replaceChildren();
    for (const request of state.requests) {
      const option = document.createElement('option');
      option.value = request.id;
      option.textContent = `${request.kind} · ${request.state} · ${request.hash || 'hash not saved'}`;
      select.append(option);
    }
    if ([...select.options].some(option => option.value === selected)) select.value = selected;
    else if (pending(state)) select.value = pending(state).id;
    const batches = element('batch');
    const chosen = batches.value;
    batches.replaceChildren();
    for (const batch of state.batches) {
      const option = document.createElement('option');
      option.value = batch.id;
      option.textContent = `${batch.id.slice(0, 12)}…${batch.replayOnly ? ' · recovered, retry only' : ''}`;
      batches.append(option);
    }
    batches.value = state.batches.some(batch => batch.id === chosen) ? chosen : state.batches.at(-1)?.id || '';
  }
  async function prepare(kind = 'create') {
    const version = walletVersion;
    const deadline = AbortSignal.timeout(60000);
    const current = () => {
      if (deadline.aborted) throw Error('Storage quote timed out. Retry the check.');
      if (version !== walletVersion) throw Error('Wallet changed. Review the storage cost again.');
    };
    try {
      await Promise.race([
        readCost(kind, current),
        new Promise((_,reject) => deadline.addEventListener('abort',
          () => reject(Error('Storage quote timed out. Retry the check.')), {once:true}))
      ]);
    } finally {
      if (element('cost').textContent === 'Reading the current storage cost…')
        element('cost').textContent = 'No current quote. Check the Sepolia account and retry.';
    }
  }
  async function readCost(kind, current) {
    const previous = quote;
    quote = undefined;
    clearTimeout(quoteTimer);
    element('pay').disabled = true; element('authorization').disabled = true;
    element('cost').textContent = 'Reading the current storage cost…';
    const chosenBatch = element('batch').value;
    const { payer } = await wallet();
    current();
    const days = Number(element('days').value);
    if (!Number.isInteger(days) || days < 1 || days > 365) throw new Error('Choose 1 to 365 days.');
    return custody.run(async (state, save, live) => {
      current();
      if (state.requests.some(request => request.state === 'prepared' && request.imported !== true)) {
        for (const request of state.requests) if (request.state === 'prepared' && request.imported !== true) request.state = 'not-sent';
        await save(); // The send boundary always persists "unknown" before calling the wallet.
      }
      current();
      requests(state);
      if (!state.backupSaved || !element('saved').checked) throw new Error('Save your encrypted storage backup and acknowledge it before paying.');
      if (pending(state)) throw new Error('Check the pending storage payment before preparing another one.');
      const { block, pin } = await source();
      current();
      const codes = await identity(pin);
      current();
      const [paused] = await call(pin, POSTAGE, encode('paused'));
      const [minimumBucket] = await call(pin, POSTAGE, encode('bucket'));
      if (BigInt('0x' + paused) !== 0n || BigInt('0x' + minimumBucket) > BigInt(BUCKET)) throw new Error('The storage contract is paused or its supported batch parameters changed. No payment was prepared.');
      const { initial, total, daily } = await funding(pin, days);
      current();
      const [decimals] = await call(pin, TOKEN, encode("decimals"));
      const digits = Number(BigInt('0x' + decimals));
      if (digits > 24) throw new Error('Unsupported storage token display.');
      const [balance] = await call(pin, TOKEN, encode('balance', word(payer)));
      const approval = await needsApproval(pin, payer, total);
      current();
      live();
      if (BigInt('0x' + balance) < total) {
        if ((await wallet()).payer !== payer) throw Error('Account changed. Check the cost again.');
        current();
        element('cost').textContent = `You have ${amount(BigInt('0x' + balance), digits)} sBZZ; need ${amount(total, digits)} sBZZ; shortfall ${amount(total - BigInt('0x' + balance), digits)} sBZZ. Sepolia ETH for network gas is separate.`;
        element('pay').textContent = 'Storage funding needed';
        throw new Error('Fund the selected wallet, then refresh this storage cost. No approval or purchase was requested.');
      }
      const batch = state.batches.find(batch => batch.id === chosenBatch);
      if (kind === 'topup') {
        if (!batch) throw new Error('No storage batch exists to extend.');
        await batchState(batch, state.owner, pin);
      }
      live();
      if ((await wallet()).payer !== payer)
        throw Error('Payment account changed. Check the cost again.');
      current();
      live();
      if (Number(element('days').value) !== days || (kind === 'topup' && element('batch').value !== chosenBatch)) throw new Error('Storage choices changed. Review the cost again.');
      const nonce = hex(crypto.getRandomValues(new Uint8Array(32)));
      quote = { kind, payer, owner: state.owner, codes, initial: initial.toString(), total: total.toString(),
        days, nonce, batch: kind === 'topup' ? batch.id : null, block, created: Date.now(),
        approval };
      const estimatedDays = daily > 0n ? Number(initial * 100n / daily) / 100 : days;
      element('cost').textContent = `Account ${payer} · ${amount(BigInt('0x' + balance), digits)} sBZZ available. ${kind === 'topup' ? 'Extend storage' : 'New reusable storage batch'}: ${amount(total, digits)} sBZZ on Sepolia, plus wallet-shown gas. Approximately ${estimatedDays} days at the current price; duration changes if the storage price changes. The Chiado moderation fee is separate. No automatic renewal.`;
      element('pay').textContent = quote.approval ? 'Approve exact storage amount in wallet' : kind === 'topup' ? 'Extend storage in wallet' : 'Buy storage in wallet';
      element('pay').disabled = false; element('authorization').disabled = false;
      quoteTimer = setTimeout(expireQuote, 60000);
      tell(previous && previous.total !== quote.total ? 'The storage cost changed. Review the new amount above before authorizing it.' : quote.approval ? 'First authorize the exact spending amount. This approval does not purchase storage.' : 'Review this cost before purchasing storage.');
    });
  }
  async function send() {
    if (!quote || Date.now() - quote.created > 60000) throw new Error('Refresh the storage quote before paying.');
    const reviewed = quote;
    const { provider, payer } = await wallet();
    if (payer !== reviewed.payer) throw new Error('Wallet account changed. Refresh the storage quote.');
    let sentId;
    await custody.run(async (state, save, live) => {
      if (state.owner !== reviewed.owner || !state.backupSaved || !element('saved').checked || pending(state)) throw new Error('Storage state changed. Check recovery before paying.');
      const { block, pin } = await source();
      if (JSON.stringify(await identity(pin)) !== JSON.stringify(reviewed.codes)) throw new Error('Storage contract code changed.');
      const current = await funding(pin, reviewed.days);
      if (current.initial !== BigInt(reviewed.initial) || current.total !== BigInt(reviewed.total)) throw new Error('Storage price changed. Refresh and review the new quote.');
      const approve = await needsApproval(pin, payer, current.total);
      if (approve !== reviewed.approval) throw new Error('Allowance changed. Refresh the quote to review the applicable action.');
      const target = approve ? TOKEN : POSTAGE;
      const calldata = intentData(approve ? 'approve' : reviewed.kind, reviewed);
      if (reviewed.kind === 'topup') await batchState(state.batches.find(batch => batch.id === reviewed.batch), state.owner, pin);
      const nonce = await rpc('eth_getTransactionCount', [payer, 'pending']);
      quantity(nonce);
      const transaction = { chainId: CHAIN, from: payer, to: target, data: calldata, value: '0x0', nonce };
      await rpc('eth_estimateGas', [transaction]);
      const request = { id: hex(crypto.getRandomValues(new Uint8Array(16))), kind: approve ? 'approve' : reviewed.kind,
        state: 'prepared', payer, target, data: calldata, nonce, anchor: block, quote: reviewed, hash: null };
      state.requests.push(request);
      await save(); // Durable intent before any wallet send, including unknown outcomes.
      try {
        live();
        const checked = await wallet();
        if (checked.provider !== provider || checked.payer !== payer) throw new Error('Wallet context changed. Refresh the quote.');
        request.state = 'unknown';
        isolated?.stageStorage(request, false);
        await save();
        const finalContext = await wallet();
        if (finalContext.provider !== provider || finalContext.payer !== payer) throw new Error('Wallet context changed. Refresh the quote.');
        live();
        if (quote !== reviewed || !element('saved').checked || Date.now() - reviewed.created > 60000) throw new Error('Storage quote or backup acknowledgement changed. Review the cost again.');
      } catch (error) {
        request.state = 'not-sent';
        await save();
        throw error;
      }
      try {
        request.hash = hash(await provider.request({ method: 'eth_sendTransaction', params: [transaction] }));
        request.state = 'sent';
        volatileRequest = structuredClone(request);
      } catch (error) {
        if (isolated && error?.notSent===true) {
          request.state = 'not-sent';
          await save();
          throw error;
        }
        request.state = error?.code === 4001 ? 'rejected' : 'unknown';
        await save();
        throw new Error(request.state === 'rejected' ? 'Storage payment declined. No retry was sent.' : 'The storage payment outcome is uncertain. Check it before another payment.');
      }
      try { await save(); } catch {
        throw new Error(`The wallet returned ${request.hash}, but saving failed. Keep this hash and check the saved request before another payment.`);
      }
      requests(state);
      sentId = request.id;
      element('request').value = request.id;
      tell(`${request.kind === 'approve' ? 'Spending approval' : request.kind === 'create' ? 'Storage purchase' : 'Storage renewal'} submitted. Checking confirmation automatically. No second payment will be sent.`);
    });
    quote = undefined;
    element('pay').disabled = true; element('authorization').disabled = true;
    await followReceipt(sentId);
  }
  async function followReceipt(id) {
    const until = Date.now() + 60000;
    while (custody.isUnlocked() && Date.now() < until) {
      try { if (await reconcile(id)) return; } catch { /* Keep the durable request uncertain. */ }
      await new Promise(resolve => setTimeout(resolve, 5000));
    }
    if (custody.isUnlocked()) tell('Storage payment is still pending or could not be verified. It is saved. Use Check storage payment later; no new payment was sent.');
  }
  async function reconcile(id = null) {
    const selected = id || element('request').value;
    const suppliedHash = id ? '' : element('hash').value.trim();
    let nextPurchase;
    const result = await custody.run(async (state, save, live) => {
      const request = state.requests.find(request => request.id === selected);
      if (!request) throw new Error('Choose a saved storage request.');
      const wasUnresolved = ['prepared', 'sent', 'unknown'].includes(request.state);
      if (request.payer !== request.quote.payer || request.quote.owner !== state.owner ||
          request.target !== (request.kind === 'approve' ? TOKEN : POSTAGE) ||
          request.data !== intentData(request.kind, request.quote)) throw new Error('Saved storage request does not match this account and purchase intent.');
      const savedHashes = [request.hash, request.replacementHash, ...(request.replacementHashes || []), volatileRequest?.id === request.id ? volatileRequest.hash : null].filter(Boolean);
      const candidate = suppliedHash || request.replacementHash || savedHashes[0];
      if (!candidate) {
        const inline=document.getElementById('content-storage-inline');
        if (panel.parentElement === inline) { inline.hidden=false; inline.open=true; }
        for (let parent=element('hash').parentElement;parent;parent=parent.parentElement) if(parent.tagName==='DETAILS')parent.open=true;
        element('hash').focus();
        throw new Error('No hash was saved for this request. Copy its transaction hash from wallet activity and check it here. No new payment will be sent.');
      }
      const txHash = hash(candidate);
      const known = savedHashes.includes(txHash);
      const { block } = await source();
      const receipt = await rpc('eth_getTransactionReceipt', [txHash]);
      if (!receipt) throw new Error('Storage transaction is still pending or unavailable. No new payment was sent.');
      const transaction = await rpc('eth_getTransactionByHash', [txHash]);
      const canonical = await rpc('eth_getBlockByNumber', [receipt.blockNumber, false]);
      if (!transaction || canonical?.hash !== receipt.blockHash || canonical?.number !== receipt.blockNumber ||
          transaction.blockHash !== receipt.blockHash || transaction.blockNumber !== receipt.blockNumber ||
          transaction.hash?.toLowerCase() !== txHash || receipt.transactionHash?.toLowerCase() !== txHash ||
          quantity(transaction.chainId) !== BigInt(CHAIN) || address(transaction.from) !== request.payer ||
          quantity(transaction.nonce) !== quantity(request.nonce) || address(receipt.from) !== request.payer ||
          quantity(block.number) < quantity(receipt.blockNumber)) {
        throw new Error('Storage receipt is not yet canonical and confirmed. Retry later.');
      }
      if (!known) {
        const boundary = await rpc('eth_getBlockByNumber', [request.anchor.number, false]);
        if (boundary?.hash !== request.anchor.hash || quantity(receipt.blockNumber) <= quantity(request.anchor.number)) {
          throw new Error('The supplied hash cannot be bound to this saved request boundary. Keep the original wallet-returned hash.');
        }
      }
      if (![0n, 1n].includes(quantity(receipt.status))) throw new Error('Storage receipt status is invalid.');
      const matches = typeof transaction.to === 'string' && typeof receipt.to === 'string' &&
        address(transaction.to) === request.target && address(receipt.to) === request.target &&
        transaction.input?.toLowerCase() === request.data.toLowerCase() && BigInt(transaction.value) === 0n;
      if (!matches) request.state = 'replaced';
      else if (BigInt(receipt.status) === 0n) request.state = 'reverted';
      else if (BigInt(receipt.status) === 1n) {
        if (request.kind === 'create') {
          const q = request.quote;
          const batchId = bindings.storageHash(unhex(word(BigInt(request.payer)) + q.nonce));
          const event = bindings.storageHash(new TextEncoder().encode('BatchCreated(bytes32,uint256,uint256,address,uint8,uint8,bool)'));
          const logs = receipt.logs.filter(log => log.address?.toLowerCase() === POSTAGE && log.topics?.length === 2 &&
            log.topics[0]?.toLowerCase() === event && log.topics[1]?.toLowerCase() === batchId);
          if (logs.length !== 1) throw new Error('Storage batch receipt does not match the reviewed purchase.');
          const values = words(logs[0].data, 6);
          if (BigInt('0x' + values[0]) !== BigInt(q.total) || !matchesBatch(values.slice(2), state.owner)) {
            throw new Error('Storage batch parameters do not match the approved purchase.');
          }
          const { pin } = await source();
          if (JSON.stringify(await identity(pin)) !== JSON.stringify(q.codes)) throw new Error('Storage code changed.');
          const batch = { id: batchId, codes: q.codes, replayOnly: request.imported === true, counters: {}, stamps: {} };
          // Receipt confirmation is historical fact. A batch may have expired
          // since purchase; current usability is checked separately before upload.
          if (!state.batches.some(old => old.id === batchId)) state.batches.push(batch);
        }
        request.state = 'confirmed';
      } else throw new Error('Storage receipt status is invalid.');
      request.receiptHash = txHash;
      if (matches) request.hash ??= txHash;
      else request.replacementHash = txHash;
      if ((await rpc('eth_getBlockByNumber', [receipt.blockNumber, false]))?.hash !== receipt.blockHash) throw new Error('Storage receipt changed during verification. Retry the check.');
      live();
      await save();
      if (volatileRequest?.id === request.id) volatileRequest = undefined;
      requests(state);
      quote = undefined;
      element('pay').disabled = true; element('authorization').disabled = true;
      if (request.state === 'confirmed' && request.kind === 'approve') {
        if (wasUnresolved) nextPurchase = { kind: request.quote.kind, payer: request.payer, total: request.quote.total };
        tell(wasUnresolved ? 'Spending approval confirmed. Storage has not been purchased yet. Checking the current purchase cost…' : 'This spending approval is already confirmed. It is not a storage purchase.');
      } else if (request.state === 'confirmed') {
        element('pay').textContent = request.kind === 'create' ? 'Storage purchased' : 'Storage renewed';
        element('backup').textContent = 'Save updated storage backup';
        if (request.kind === 'create' && wasUnresolved) {
          element('account-details').open = true;
          element('backup-status').textContent = 'Your earlier backup predates this batch. Save an updated copy before leaving.';
        }
        tell(`${request.kind === 'create' ? 'Storage purchased' : 'Storage renewed'}. Save an updated backup containing the batch, using the same passphrase. Your selected file is kept; upload readiness is checked next.`);
      } else tell(`Storage transaction ${request.state}. No automatic replacement purchase was made.`);
      return request.state;
    });
    if (nextPurchase) {
      try {
        if ((await wallet()).payer !== nextPurchase.payer) throw new Error('Account changed.');
        await prepare(nextPurchase.kind);
        if (quote && quote.total !== nextPurchase.total) tell('The cost changed since the spending approval. Review the new amount above before authorizing the next action.');
      } catch (error) { tell(`Spending approval is confirmed, but storage is not purchased. ${String(error?.message || 'Refresh the storage cost to continue.')}`); }
    }
    return result;
  }
  async function cancelPayment() {
    const selected = element('request').value;
    const { provider, payer } = await wallet();
    return custody.run(async (state, save, live) => {
      const request = state.requests.find(request => request.id === selected);
      if (!request || !['unknown', 'sent'].includes(request.state) || request.payer !== payer) throw new Error('Choose an uncertain request belonging to this wallet.');
      if (request.quote.owner !== state.owner || request.quote.payer !== payer ||
          request.target !== (request.kind === 'approve' ? TOKEN : POSTAGE) ||
          request.data !== intentData(request.kind, request.quote)) throw new Error('Saved storage request does not match its purchase intent.');
      const nonce = quantity(request.nonce);
      if (quantity(await rpc('eth_getTransactionCount', [payer, 'latest'])) > nonce) throw new Error('This nonce is already used. Find its transaction hash in your wallet and check that receipt.');
      const approved = isolated ? await isolated.confirmCancel(request) :
        confirm(`Replace the transaction at nonce ${nonce} for ${payer}? This sends 0 ETH to the same account and costs Sepolia gas. It may replace the original ${request.kind} request. Check its status first if you want that payment to complete.`);
      if (!approved) return;
      request.cancelAttempted = true;
      isolated?.stageStorage(request, true);
      await save();
      const checked = await wallet();
      if (checked.provider !== provider || checked.payer !== payer) throw new Error('Wallet context changed. No cancellation was sent.');
      live();
      const replacement = hash(await provider.request({ method: 'eth_sendTransaction', params: [{ chainId: CHAIN, from: payer,
        to: payer, data: '0x', value: '0x0', nonce: request.nonce }] }));
      request.replacementHash = replacement;
      request.replacementHashes ??= [];
      if (!request.replacementHashes.includes(replacement)) request.replacementHashes.push(replacement);
      volatileRequest = { id: request.id, hash: replacement };
      try { await save(); } catch { throw new Error(`Keep cancellation hash ${replacement}. Saving failed; check this hash before another payment.`); }
      tell(`Cancellation submitted: ${replacement}. Check storage payment after confirmation. The original payment may have won the race; no new purchase is allowed yet.`);
    });
  }
  async function upload(bytes, reference, checkOnly = false, dispatch = () => {}, kind = 'file', retry = false) {
    const file = selectedFile();
    const contentAttempt = kind === 'file' && checkedReference === reference && checkedFile === file;
    if (isolated && bytes.length === 0) throw Error('An empty upload cannot be verified.');
    if (!(bytes instanceof Uint8Array) || bytes.length > 262144) throw new Error('File exceeds the browser upload limit.');
    const chunks = [...new Map(bindings.storageChunks(bytes)).entries()];
    if (chunks.at(-1)[0] !== hash(reference)) throw new Error('Upload bytes do not match the prepared reference.');
    return custody.run(async (state, save, unlocked) => {
      const live = () => {
        unlocked();
        if (contentAttempt && file !== selectedFile()) throw Error('File selection changed. Check the original file before retrying.');
      };
      if (pending(state) || volatileRequest) throw Object.assign(new Error('Check the saved storage payment before continuing.'), { code: 'STORAGE_PAYMENT_REQUIRED' });
      if (checkOnly && kind === 'file' && !retry && state.uploads?.[reference]) return Uint8Array.of(1);
      // Check again under the allocation lock. A different tab may have sent
      // these bytes since the last readiness check.
      if (!checkOnly && state.uploads?.[reference] && !retry)
        throw Object.assign(Error('Check the earlier upload first.'), {code:'CHECK_PREVIOUS_UPLOAD'});
      const { pin } = await source();
      const codes = await identity(pin);
      let batch = state.batches.findLast(candidate => chunks.every(([address]) => candidate.stamps?.[address]));
      if (!batch) batch = state.batches.findLast(candidate => candidate.replayOnly === false);
      if (!batch) throw Object.assign(new Error('No usable storage batch for these bytes. Set up storage; restored batches can only reuse saved stamps.'), { code: 'STORAGE_BATCH_REQUIRED' });
      if (JSON.stringify(codes) !== JSON.stringify(batch.codes)) throw new Error('Storage contract identity changed.');
      try { await batchState(batch, state.owner, pin); }
      catch (error) {
        const replacement = state.batches.findLast(candidate => candidate.replayOnly === false && candidate.id !== batch.id);
        if (error?.code !== 'STORAGE_BATCH_EXPIRED' || !replacement) throw error;
        if (JSON.stringify(codes) !== JSON.stringify(replacement.codes)) throw new Error('Storage contract identity changed.');
        await batchState(replacement, state.owner, pin);
        batch = replacement;
        if (!checkOnly) tell('The previous batch expired. Using your newer prepaid batch for these same bytes; no purchase is being made.');
      }
      const used = new Set();
      for (const [address, entry] of Object.entries(batch.stamps)) {
        hash(address);
        if (!Array.isArray(entry) || entry.length !== 2 || !/^[0-9a-f]{16}$/.test(entry[0]) || !/^[0-9a-f]{16}$/.test(entry[1])) throw new Error('Storage allocation history is invalid.');
        const bucket = parseInt(address.slice(2, 6), 16);
        const index = BigInt('0x' + entry[0]);
        const offset = Number(index & 0xffffffffn);
        if (index >> 32n !== BigInt(bucket) || offset >= 4 || used.has(entry[0]) ||
            !Number.isInteger(batch.counters[bucket]) || batch.counters[bucket] <= offset || batch.counters[bucket] > 4) {
          throw new Error('Storage allocation history conflicts. Keep your backup; no chunk was sent.');
        }
        used.add(entry[0]);
      }
      const timestamp = (BigInt(Date.now()) * 1000000n).toString(16).padStart(16, '0');
      if (timestamp.length !== 16) throw new Error('Storage timestamp is invalid.');
      for (const [address] of chunks) {
        if (batch.stamps[address]) continue;
        if (batch.replayOnly !== false) throw Object.assign(new Error('This restored batch only permits retries using saved stamps. Review a new batch for new uploads.'), { code: 'STORAGE_BATCH_REQUIRED' });
        const bucket = parseInt(address.slice(2, 6), 16);
        const next = batch.counters[bucket] ?? 0;
        if (!Number.isInteger(next) || next < 0) throw new Error('Storage allocation history is invalid. Keep your backup.');
        if (next >= 4) throw Object.assign(new Error('A storage bucket is full. Review a new batch; existing uploads are kept.'), { code: 'STORAGE_BATCH_REQUIRED' });
        batch.stamps[address] = [bucket.toString(16).padStart(8, '0') + next.toString(16).padStart(8, '0'), timestamp];
        batch.counters[bucket] = next + 1;
      }
      // A readiness check uses a freshly decrypted copy only: no stamp allocation
      // is saved, no content is pushed and no wallet provider is requested.
      live();
      if (checkOnly) return Uint8Array.of(state.uploads?.[reference] ? 1 : 0);
      state.uploads ??= {};
      state.uploads[reference] = { batch: batch.id, state: 'prepared' };
      isolated?.stageUpload(batch.id, chunks.map(([address]) => [address, ...batch.stamps[address]]));
      await save(); // All indices and timestamps are durable before signing or sending.
      live();
      const secret = unhex(state.secret);
      const current = () => { try { live(); return true; } catch { return false; } };
      try {
        const { pushSwarm, readSwarm } = isolated ?? await import('./swarm/read.js');
        let done = 0;
        for (const [address, chunk] of chunks) {
          live();
          const [index, time] = batch.stamps[address];
          const stamp = bindings.storageStamp(secret, unhex(address.slice(2)), unhex(batch.id.slice(2)), unhex(index), unhex(time));
          tell(`Saving to Swarm: ${++done} of ${chunks.length} chunks. Keep this tab open.`);
          if (contentAttempt) document.getElementById('content-feedback').textContent = `Uploading: ${done} of ${chunks.length} chunks. Keep this tab open; an interrupted result may still have stored bytes.`;
          dispatch();
          await pushSwarm(chunk, address, stamp, { isCurrent: current, onStatus: tell });
        }
        if (contentAttempt) document.getElementById('content-feedback').textContent = 'Upload sent. Verifying exact readback before reporting success…';
        const readback = await readSwarm(reference, 262144, 10, { isCurrent: current, onStatus: tell })
          .catch(() => { throw Object.assign(Error('Chunks sent. Exact readback unavailable.'), {code:'READBACK_UNAVAILABLE'}); });
        live();
        if (readback.length !== bytes.length || readback.some((byte, i) => byte !== bytes[i])) {
          const failure = new Error('Upload readback does not match. Retry with the saved stamps; no new storage purchase was made.');
          failure.code = 'UPLOAD_CONTENT_MISMATCH';
          throw failure;
        }
        state.uploads[reference].state = 'verified';
        await save();
        tell('Upload and exact readback verified. Save an updated storage backup. Storage still needs renewal before its batch expires.');
        return readback;
      } finally { secret.fill(0); }
    });
  }
  async function sendBytes(bytes, reference, kind, retry) {
    let dispatched = false;
    const file = kind === 'file' && checkedReference === reference && checkedFile === selectedFile() ? checkedFile : undefined;
    if (kind === 'file' && !file) throw Object.assign(Error('Recheck this file.'),{code:'BROWSER_UPLOAD_NOT_SENT'});
    ++stateRead;
    clearTimeout(refreshTimer);
    checkedUntil = 0;
    if (busy || transferring) throw Object.assign(Error('Finish the storage action first.'), {code:'BROWSER_UPLOAD_NOT_SENT'});
    transferring = true;
    feedback = 'status';
    try {
      await checkingStorage;
      if (!custody.isUnlocked()) throw Object.assign(Error('Unlock publishing storage before uploading.'),{code:'STORAGE_LOCKED'});
      const result = await upload(bytes, reference, false, () => { dispatched = true; }, kind, retry);
      if (file && file === selectedFile()) {
        uploadedFile = file;
        publishState({ action: 'uploaded', reason: 'Uploaded to Swarm. Exact bytes were read back and verified.', target: 'postage-status' });
      }
      return result;
    }
    catch (error) {
      if (!['UPLOAD_CONTENT_MISMATCH','READBACK_UNAVAILABLE','CHECK_PREVIOUS_UPLOAD','STORAGE_LOCKED','STORAGE_PAYMENT_REQUIRED','STORAGE_BATCH_REQUIRED','STORAGE_BATCH_EXPIRED'].includes(error?.code))
        error = Object.assign(Error(error?.message || 'Storage unavailable.'), {code: dispatched ? 'BROWSER_UPLOAD_UNCERTAIN' : 'BROWSER_UPLOAD_NOT_SENT'});
      if (!file) {
        element('account-details').open = true;
        element('status').textContent = error.message;
      }
      tell(error.message);
      if (file && file === selectedFile()) {
        checkedUntil = Date.now() + 60000;
        const verify = dispatched || error.code === 'CHECK_PREVIOUS_UPLOAD';
        if (verify) retryFile = undefined;
        publishState({action:verify ? 'verify':'retry-check',reason:verify ? 'Check the saved bytes before retrying.' : 'No new bytes sent. Recheck storage.',target:'postage-status'});
      }
      throw error;
    } finally {
      transferring = false;
      if (!file) void refreshUploadState();
    }
  }
  Object.defineProperties(globalThis, {
    swarmUploadBytes: {value:(bytes, ref) => sendBytes(bytes,ref,'file',uploadState.action === 'retry')},
    swarmPublishDescription: {value:(bytes, ref) => sendBytes(bytes,ref,'description',false)},
    swarmRepublishDescription: {value:(bytes, ref) => sendBytes(bytes,ref,'description',true)},
  });
  Object.defineProperty(globalThis, 'swarmVerifyUpload', { value: async (bytes, reference) => {
    const file = !description && checkedReference === reference && checkedFile === selectedFile() ? checkedFile : undefined;
    try {
      const { readSwarm } = isolated ?? await import('./swarm/read.js');
      const result = await readSwarm(reference, 262144, 10, { isCurrent: () => !file || file === selectedFile(), onStatus: () => {} });
      if (result.length !== bytes.length || result.some((byte, i) => byte !== bytes[i])) {
        throw Object.assign(new Error('Upload readback does not match the original bytes.'), { code: 'UPLOAD_CONTENT_MISMATCH' });
      }
      if (file && file === selectedFile()) {
        uploadedFile = file;
        publishState({ action: 'uploaded', reason: 'Uploaded to Swarm. Exact bytes were read back and verified.', target: 'postage-status' });
      }
      return result;
    } catch (error) {
      if (file && file === selectedFile()) {
        retryFile = file;
        checkedUntil = 0;
        void refreshUploadState();
      }
      if (error?.code === 'UPLOAD_CONTENT_MISMATCH') throw error;
      throw Object.assign(Error('Readback unavailable.'), {code:'READBACK_UNAVAILABLE'});
    }
  } });

  const panel = document.createElement('section');
  panel.className = 'step-card';
  panel.id = 'browser-storage';
  panel.innerHTML = `<h2>Storage for publishing</h2>
<p id="postage-next" role="status"></p><div class="source-layout"><section class="storage-account"><details id="postage-account-details" open><summary>Storage account and backup</summary>
<div id="postage-password-section"><label for="postage-password">Storage passphrase</label><p id="postage-password-help" class="hint">Use 12–1,024 characters. This protects your storage backup; it is not your MetaMask password or seed phrase. Keep it separately from the downloaded file.</p><input id="postage-password" type="password" autocomplete="off" minlength="12" maxlength="1024" aria-describedby="postage-password-help"></div>
<div class="actions"><button id="postage-create" type="button">Create storage account</button><button id="postage-unlock" type="button" class="secondary">Unlock storage</button><button id="postage-lock" type="button" class="utility">Lock</button></div>
<p id="postage-account-status" role="status" aria-live="polite"></p>
<div class="actions"><button id="postage-backup" type="button" class="secondary">Save encrypted storage backup</button></div>
<p id="postage-backup-status" role="status" aria-live="polite"></p><fieldset id="postage-backup-ack" class="storage-guard" disabled><label class="check"><input id="postage-saved" type="checkbox" disabled><span id="postage-backup-kind">I saved the downloaded backup and can recover its passphrase.</span></label></fieldset>
<details><summary>Restore storage</summary><p>Keep your draft and original files too. Restored batches can retry saved uploads. New content needs a new batch because an old backup cannot prove that its stamp counters are current. Check your wallet for payments newer than the backup before buying storage again.</p><label for="postage-restore">Encrypted storage backup</label><input id="postage-restore" type="file" accept="application/json"></details>
</details></section><details class="storage-funding"><summary id="postage-credit-label">Storage credit · Sepolia</summary><div id="postage-wallet-slot"></div><button id="postage-wallet" type="button" class="secondary">Connect wallet on Sepolia</button><p id="postage-network-status" role="status"></p>
<label for="postage-days">Approximate storage days</label><input id="postage-days" type="number" min="1" max="365" value="30">
<div class="actions" id="postage-new-slot"><button id="postage-quote" type="button" class="secondary">Review storage cost</button></div>
<details><summary>Manage storage or renewal</summary><label for="postage-batch">Storage batch</label><select id="postage-batch"></select><button id="postage-extend" type="button" class="secondary">Review renewal cost</button><div id="postage-manage-new"></div></details>
<p id="postage-cost"></p><fieldset id="postage-authorization" class="storage-guard" disabled><button id="postage-pay" type="button" data-primary="true" disabled>Review storage cost first</button></fieldset>
<p id="postage-checkout-status" role="status" aria-live="polite"></p></details></div><p id="postage-status" class="status" role="status" aria-live="polite"></p>
<details><summary>Storage payment recovery</summary><label for="postage-request">Saved storage request</label><select id="postage-request"></select><details><summary>Missing or replacement transaction hash</summary><label for="postage-hash">Transaction hash from wallet activity</label><input id="postage-hash" spellcheck="false"></details><button id="postage-check" type="button" class="secondary">Check storage payment</button><button id="postage-cancel" type="button" class="utility">Cancel uncertain request (Sepolia gas)</button><p>An uncertain payment blocks another storage payment. A confirmed cancellation or replacement at the same nonce can release that block.</p></details>
<button id="postage-resume" type="button" class="secondary">Back to selected file</button>
<button id="postage-return" type="button" class="secondary">Return selected wallet to Chiado</button>`;
  document.getElementById('account-storage').append(panel);
  element('resume').addEventListener('click', () => {
    const host = panel.closest('#content-storage-inline, #review-storage');
    if (!host || host.hidden) return;
    const file = host.id === 'content-storage-inline';
    const target = file ? document.getElementById('uploadcontent')
      : document.querySelector('#description-step > button:not([hidden]):enabled, #description-step > .actions > button:not([hidden]):enabled');
    host.open = false;
    if (target && !target.hidden && !target.disabled) target.focus();
    else if (file && !document.getElementById('local-inspection').hidden && !document.getElementById('localack').checked) document.getElementById('localack').focus();
    else host.querySelector('summary').focus();
  });
  document.addEventListener('publisher-wallet-changed', () => {
    walletVersion++;
    const selected = isolated?.storageAccount();
    document.getElementById('storage-connection').textContent = selected
      ? `Sepolia · ${selected.slice(0,8)}…${selected.slice(-4)} · storage only` : '';
    quote = undefined;
    element('authorization').disabled = element('pay').disabled = true;
    element('network-status').textContent = isolated?.onSepolia() ? 'Connected to Sepolia for storage.' : 'Storage payments require Sepolia.';
    if (element('cost').textContent) element('cost').textContent = 'Wallet changed. Refresh the quote before paying.';
    if (!busy && !transferring) void refreshUploadState();
    queueMicrotask(notify);
  });
  document.dispatchEvent(new Event('publisher-storage-state'));
  document.getElementById('wallet-picker').addEventListener('change', () => {
    document.dispatchEvent(new Event('publisher-wallet-changed'));
  });
  const action = (id, run) => element(id).addEventListener('click', () => perform(run, id));
  for (const id of ['days', 'batch']) element(id).addEventListener('input', () => {
    walletVersion++;
    invalidateQuote();
    element('cost').textContent = 'Review the cost for the changed storage choices.';
  });
  async function perform(run, id) {
    if (busy || transferring) { tell('Finish the current storage action first.'); return; }
    busy = true;
    feedback = ['create', 'unlock', 'restore'].includes(id) ? 'account-status' : ['backup','saved'].includes(id) ? 'backup-status' : ['wallet', 'return'].includes(id) ? 'network-status' : 'checkout-status';
    const button = element(id);
    const label = button?.textContent;
    const working = ({create:'Creating storage account…',unlock:'Unlocking storage…',backup:'Preparing backup…',wallet:'Checking / switching network…',return:'Checking / switching network…',quote:'Checking storage cost…',extend:'Checking renewal cost…',pay:'Waiting for wallet…',check:'Checking payment…'})[id] || 'Working…';
    if (button?.tagName === 'BUTTON') { button.disabled = true; button.textContent = working; }
    tell(working);
    ++stateRead;
    checkedUntil = 0;
    panel.setAttribute('aria-busy','true');
    publishState({ action:'wait', reason:'Storage action in progress.',target:'postage-status' });

    try {
      // Network selection needs the original click's transient activation.
      if (!['wallet','return'].includes(id)) await checkingStorage;
      await run();
    }
    catch (error) {
      if (error?.name === 'OperationError' && id === 'unlock') tell('Could not unlock storage. Check your storage passphrase and retry.');
      else if (error?.name === 'OperationError' && id === 'restore') tell('Could not restore storage. Check the passphrase and select the backup again.');
      else tell(String(error?.message || 'Storage operation failed. Keep your backup.'));
    }
    finally {
      busy = false; panel.removeAttribute('aria-busy'); notify();
      if (button?.tagName === 'BUTTON' && button.textContent === working) { button.textContent = label; button.disabled = false; }
      if (id === 'pay' && !quote) { element('pay').disabled = true; element('authorization').disabled = true; if (element('pay').textContent === label) element('pay').textContent = 'Review storage state before continuing'; }
      await refreshUploadState(); expireQuote();
    }
  }
  const password = () => { const value = element('password').value; element('password').value = ''; return value; };
  async function showAccount(owner) {
    await custody.run(async state => { requests(state); element('saved').checked = state.backupSaved === true && state.backupExported === true; element('saved').disabled = !state.backupExported; element('backup-ack').disabled = element('saved').disabled; });
    for (const id of ['status','checkout-status','backup-status','network-status','description-feedback','transaction-feedback']) {
      const node = id.endsWith('-feedback') ? document.getElementById(id) : element(id);
      if (/locked or changed|unlock (publishing )?storage|storage locked/i.test(node.textContent)) node.textContent = '';
    }
    tell('Storage unlocked. Your publication is kept.');
  }
  action('create', async () => { await showAccount(await custody.create(password())); tell('Storage account created and unlocked. Download its encrypted backup before acknowledging it. No storage was purchased.'); });
  action('unlock', async () => showAccount(await custody.unlock(password())));
  element('lock').addEventListener('click', () => { custody.lock(); quote = undefined; element('pay').disabled = true; element('authorization').disabled = true; tell('Storage locked. Saved work is retained.'); void refreshUploadState(); });
  action('backup', async () => {
    const {raw, batches} = await custody.backup();
    const url = URL.createObjectURL(new Blob([raw], { type: 'application/json' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = `swarm-publisher-storage-${batches === null ? 'saved-account' : batches ? 'updated-with-batch' : 'initial'}-${new Date().toISOString().replace(/[:.]/g, '-')}.json`;
    link.click();
    backupDownloaded = true;
    element('saved').disabled = false; element('backup-ack').disabled = false;
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    tell(`Download started: ${link.download}. Confirm the file is saved before acknowledging; the browser cannot prove it is on disk. ${batches ? 'This updated backup includes your batch. Use the same passphrase; do not create a new account.' : 'Keep its passphrase separately.'} Your original content and Publisher draft are separate.`);
  });
  element('saved').addEventListener('change', () => perform(async () => {
    const saved = element('saved').checked;
    await custody.run(async (state, save) => {
      if (saved && !backupDownloaded && state.backupExported !== true) { element('saved').checked = false; throw new Error('Download the encrypted backup first, then confirm that you saved it.'); }
      state.backupSaved = saved; if (saved) state.backupExported = true; await save();
    });
    if (saved) element('credit-label').parentElement.open = true;
    tell(saved ? 'Backup acknowledged. You can review storage costs.' : 'Save and acknowledge your backup before storage payments.');
  }, 'saved'));
  element('restore').addEventListener('change', () => perform(async () => {
    const file = element('restore').files?.[0];
    element('restore').value = '';
    if (!file || file.size > 16 * 1024 * 1024 + 1024) throw new Error('Choose a supported storage backup.');
    await showAccount(await custody.restore(await file.text(), password()));
    tell('Storage restored. Keep your backup. Restored batches can only retry saved uploads.');
  }, 'restore'));
  action('wallet', async () => {
    if (isolated) {
      await isolated.connect(CHAIN);
      const {payer} = await wallet();
      tell(`Sepolia · ${payer}. Check the cost before paying.`);
      return;
    }
    const provider = bindings.storageProvider();
    await provider.request({ method: 'eth_requestAccounts' });
    const previous = BigInt(await provider.request({ method: 'eth_chainId' }));
    const label = document.getElementById('wallet-picker').selectedOptions[0]?.textContent || 'Selected wallet';
    tell(previous === BigInt(CHAIN) ? `${label} already reports Sepolia. Verifying its account…` : `${label}: requesting a switch to Sepolia. Confirm the network change in your wallet; no payment is requested.`);
    if (previous !== BigInt(CHAIN)) {
      try { await provider.request({ method: 'wallet_switchEthereumChain', params: [{ chainId: CHAIN }] }); }
      catch (error) {
        if (error?.code !== 4902) throw error;
        await source();
        await provider.request({ method: 'wallet_addEthereumChain', params: [{ chainId: CHAIN,
          chainName: 'Sepolia', nativeCurrency: { name: 'Sepolia Ether', symbol: 'ETH', decimals: 18 },
          rpcUrls: [RPC], blockExplorerUrls: ['https://sepolia.etherscan.io'] }] });
        await provider.request({ method: 'wallet_switchEthereumChain', params: [{ chainId: CHAIN }] });
      }
    }
    await wallet();
    tell(`${label} verified on Sepolia for storage. No payment was sent.`);
  });
  action('return', async () => {
    if (isolated) return;
    const provider = bindings.storageProvider();
    if (BigInt(await provider.request({ method: 'eth_chainId' })) !== 10200n) await provider.request({ method: 'wallet_switchEthereumChain', params: [{ chainId: '0x27d8' }] });
    if (bindings.storageProvider() !== provider || BigInt(await provider.request({ method: 'eth_chainId' })) !== 10200n) throw new Error('Chiado could not be verified on the selected wallet. Retry the network check.');
    tell('Selected wallet verified on Chiado. Publisher rechecks the payment account; no transaction was sent.');
  });
  action('quote', () => prepare('create'));
  action('extend', () => prepare('topup'));
  action('pay', send);
  action('check', reconcile);
  action('cancel', cancelPayment);
  document.getElementById('contentfile').addEventListener('change', () => { uploadedFile = retryFile = undefined; void refreshUploadState(); });
  const routeObserver = new MutationObserver(() => { void refreshUploadState(); });
  routeObserver.observe(document.getElementById('content-upload-actions'), { attributes: true, attributeFilter: ['data-browser-storage'] });
  routeObserver.observe(document.getElementById('file-route'), { attributes: true, attributeFilter: ['hidden'] });
  document.addEventListener('visibilitychange', () => { if (!document.hidden && !busy) void refreshUploadState(); });
  await refreshUploadState();
}
