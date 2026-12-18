import { vault, unhex } from './storage-vault.js';

const CHAIN = '0xaa36a7'; // Sepolia, Swarm testnet storage chain.
const RPC = 'https://ethereum-sepolia-rpc.publicnode.com';
const POSTAGE = '0xcdfdc3752caaa826fe62531e0000c40546ec56a6';
const TOKEN = '0x543ddb01ba47acb11de34891cd86b675f04840db';
const DEPTH = 18;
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

export async function install(bindings) {
  const custody = vault(bindings);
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
  let checkedUntil = 0;
  let stateRead = 0;
  let refreshTimer;
  const selectedFile = () => document.getElementById('contentfile').files?.[0];
  const browserRoute = () => document.getElementById('content-upload-actions').dataset.browserStorage === 'true'
    && !document.getElementById('file-route').hidden;
  const publishState = value => {
    if (value.action === 'uploaded' && uploadState.action !== 'uploaded') document.getElementById('content-storage-inline').open = false;
    uploadState = value;
    document.dispatchEvent(new Event('publisher-storage-state'));
  };
  async function refreshUploadState() {
    const read = ++stateRead;
    clearTimeout(refreshTimer);
    const file = selectedFile();
    checkedFile = undefined;
    checkedReference = undefined;
    checkedUntil = 0;
    const hasFile = Boolean(file && browserRoute());
    if (hasFile) publishState({ action: 'wait', reason: 'Checking storage for this file. No content is being sent…', target: 'postage-status' });
    const current = () => read === stateRead && file === selectedFile() && (!hasFile || browserRoute());
    let next;
    try {
      if (hasFile && file.size > 262144) {
        publishState({ action: 'invalid', reason: 'This file exceeds the 256 KiB browser-upload limit. Use an existing reference for larger content.', target: 'contentfile' });
        return;
      }
      const status = await custody.status();
      if (!current()) return;
      element('create').hidden = status !== 'missing';
      element('password-section').hidden = status === 'unlocked';
      element('unlock').hidden = status !== 'locked';
      element('lock').hidden = status !== 'unlocked';
      element('backup').hidden = status === 'missing';
      element('saved').closest('label').hidden = status !== 'unlocked';
      panel.querySelector('.storage-funding').hidden = status !== 'unlocked';
      element('check').closest('details').hidden = status !== 'unlocked';
      if (element('return').parentElement.id !== 'review-wallet-slot') element('return').hidden = status !== 'unlocked';
      if (status === 'missing') next = { action: 'setup', reason: 'Set up a storage account and prepaid storage before uploading.', target: 'postage-password' };
      else if (status === 'locked') next = { action: 'unlock', reason: 'Your saved storage account is locked.', target: 'postage-password' };
      else next = await custody.run(async state => {
        element('saved').disabled = !backupDownloaded && state.backupExported !== true; element('backup-ack').disabled = element('saved').disabled;
        element('backup').textContent = state.batches.length ? 'Save updated storage backup' : 'Save encrypted storage backup';
        const quoteHost = element(state.batches.length ? 'manage-new' : 'new-slot');
        if (element('quote').parentElement !== quoteHost) quoteHost.append(element('quote'));
        const request = pending(state);
        if (request || volatileRequest) {
          if (request) watchPayment(request);
          return { action: 'payment', reason: request?.hash ? 'Storage payment submitted. Checking confirmation automatically; no second payment will be sent.' : 'Storage payment outcome is uncertain. Check its saved request before continuing.', target: 'postage-check' };
        }
        clearTimeout(paymentTimer);
        if (!state.batches.length) return state.backupSaved
          ? { action: 'setup', reason: 'No prepaid storage batch is saved. Review storage costs before uploading.', target: 'postage-quote' }
          : { action: 'setup', reason: 'Save your encrypted storage backup and acknowledge it before reviewing storage costs.', target: 'postage-backup' };
        return null;
      });
      if (!hasFile) return;
      if (file === uploadedFile && current()) {
        publishState({ action: 'uploaded', reason: 'Uploaded to Swarm. Exact bytes were read back and verified.', target: 'postage-status' });
        return;
      }
      if (!next && current()) {
        const bytes = new Uint8Array(await file.arrayBuffer());
        if (!current()) return;
        const chunks = bindings.storageChunks(bytes);
        const reference = chunks[chunks.length - 1][0];
        const result = await upload(bytes, reference, true);
        if (!current() || !custody.isUnlocked()) return;
        checkedFile = file;
        checkedReference = reference;
        checkedUntil = Date.now() + 60000;
        next = result[0] === 1
          ? { action: 'verify', reason: 'An earlier upload of these bytes is saved. Check its readback before sending again.', target: 'postage-status' }
          : { action: 'upload', reason: 'Storage is ready for this file. Upload publishes it publicly using prepaid storage.', target: 'postage-status' };
        refreshTimer = setTimeout(() => { if (!document.hidden && !busy) void refreshUploadState(); }, 45000);
      }
    } catch (error) {
      const setup = ['STORAGE_BATCH_EXPIRED', 'STORAGE_BATCH_REQUIRED'].includes(error?.code);
      next = error?.code === 'STORAGE_PAYMENT_REQUIRED'
        ? { action: 'payment', reason: 'A storage payment needs checking before continuing. Do not buy again while it is unresolved.', target: 'postage-check' }
        : { action: setup ? 'setup' : 'retry-check', reason: setup
        ? String(error.message)
        : 'Could not verify storage for this file. No content was sent by this check; retry without buying storage again.', target: setup ? 'postage-quote' : 'postage-status' };
    }
    if (current() && next && hasFile) publishState(next);
  }
  Object.defineProperty(globalThis, 'swarmStorageState', { value: () => {
    if (busy) return { action: 'wait', reason: 'Finish the current storage action first. Your file is kept.', target: 'postage-status' };
    if (['upload', 'retry', 'verify'].includes(uploadState.action) && (!custody.isUnlocked() || checkedFile !== selectedFile() || Date.now() >= checkedUntil)) {
      return { action: 'retry-check', reason: 'Storage readiness needs a fresh check. No content will be sent by the check.', target: 'postage-status' };
    }
    return uploadState;
  } });
  Object.defineProperty(globalThis, 'swarmStorageAction', { value: () => {
    if (globalThis.swarmStorageState().action === 'retry-check') { void refreshUploadState(); return; }
    if (uploadState.action === 'payment') {
      void perform(async () => {
        let id;
        await custody.run(async state => { id = pending(state)?.id || volatileRequest?.id; requests(state); if (id) element('request').value = id; });
        await reconcile(id || null);
      }, 'check'); return;
    }
    const details = document.getElementById('content-storage-inline');
    details.hidden = false;
    details.open = true;
    const target = document.getElementById(uploadState.target) || element('status');
    for (let parent = target.parentElement; parent; parent = parent.parentElement) {
      if (parent.tagName === 'DETAILS') parent.open = true;
    }
    if (!target.matches('input,button,select,a,textarea,[tabindex]')) target.tabIndex = -1;
    target.focus();
  } });
  const element = id => document.getElementById(`postage-${id}`);
  const tell = message => { element(feedback).textContent = message; };
  function expireQuote() {
    if (busy || !quote || Date.now() - quote.created < 60000) return;
    element('pay').disabled = true; element('authorization').disabled = true;
    element('pay').textContent = 'Storage quote expired';
    element('checkout-status').textContent = 'This quote expired. Refresh the storage cost before authorizing anything.';
  }
  function watchPayment(request) {
    if (!request || (!request.hash && !(volatileRequest?.id === request.id && volatileRequest.hash))) return;
    if (paymentWatch !== request.id) { paymentWatch = request.id; paymentAttempts = 0; }
    clearTimeout(paymentTimer);
    if (paymentAttempts >= 12) return;
    paymentTimer = setTimeout(async () => {
      if (busy || document.hidden || !custody.isUnlocked()) return;
      paymentAttempts++;
      feedback = 'checkout-status';
      try { await reconcile(request.id); } catch { element('checkout-status').textContent = 'Storage payment is still pending or could not be verified. No second payment will be sent.'; }
      await refreshUploadState();
    }, 5000);
  }
  const signature = text => bindings.storageHash(new TextEncoder().encode(text)).slice(0, 10);
  const data = (name, args = []) => signature(name) + args.join('');
  function intentData(kind, q) {
    if (!/^(0|[1-9][0-9]{0,77})$/.test(q.total) || !/^(0|[1-9][0-9]{0,77})$/.test(q.initial) ||
        BigInt(q.total) !== BigInt(q.initial) * (1n << BigInt(DEPTH))) throw new Error('Invalid saved storage amount.');
    if (kind === 'approve') return data('approve(address,uint256)', [word(BigInt(POSTAGE)), word(q.total)]);
    if (kind !== q.kind) throw new Error('Invalid saved storage action.');
    if (kind === 'topup') return data('topUp(bytes32,uint256)', [hash(q.batch).slice(2), word(q.initial)]);
    if (kind !== 'create' || !/^[0-9a-f]{64}$/.test(q.nonce)) throw new Error('Invalid saved storage purchase.');
    return data('createBatch(address,uint256,uint8,uint8,bytes32,bool)', [word(BigInt(address(q.owner))), word(q.initial), word(DEPTH), word(BUCKET), q.nonce, word(1)]);
  }
  const call = async (target, name, args, pin, count = 1) => words(
    await rpc('eth_call', [{ to: target, data: data(name, args) }, pin]), count);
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
    const [token] = await call(POSTAGE, 'bzzToken()', [], pin);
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
    const provider = bindings.storageProvider();
    if (BigInt(await provider.request({ method: 'eth_chainId' })) !== BigInt(CHAIN)) throw new Error('Use the selected wallet on Sepolia for storage payments.');
    const accounts = await provider.request({ method: 'eth_accounts' });
    if (!accounts?.length) throw new Error('Connect your selected wallet for storage payments.');
    if (bindings.storageProvider() !== provider || BigInt(await provider.request({ method: 'eth_chainId' })) !== BigInt(CHAIN)) throw new Error('Wallet context changed. Review the storage action again.');
    return { provider, payer: address(accounts[0]) };
  }
  async function batchState(batch, owner, pin) {
    hash(batch.id);
    const fields = await call(POSTAGE, 'batches(bytes32)', [batch.id.slice(2)], pin, 6);
    if (abiAddress(fields[0]) === '0x' + '0'.repeat(40)) {
      const expired = new Error('Storage batch expired. Review a new storage purchase.');
      expired.code = 'STORAGE_BATCH_EXPIRED';
      throw expired;
    }
    if (abiAddress(fields[0]) !== owner || BigInt('0x' + fields[1]) !== BigInt(DEPTH) ||
        BigInt('0x' + fields[2]) !== BigInt(BUCKET) || BigInt('0x' + fields[3]) !== 1n) {
      throw new Error('Storage batch is expired or does not match this storage account.');
    }
    const [remaining] = await call(POSTAGE, 'remainingBalance(bytes32)', [batch.id.slice(2)], pin);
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
    const previous = quote;
    quote = undefined;
    clearTimeout(quoteTimer);
    element('pay').disabled = true; element('authorization').disabled = true;
    element('cost').textContent = 'Reading the current storage cost…';
    const chosenBatch = element('batch').value;
    const { payer } = await wallet();
    const days = Number(element('days').value);
    if (!Number.isInteger(days) || days < 1 || days > 365) throw new Error('Choose 1 to 365 days.');
    return custody.run(async (state, save, live) => {
      if (state.requests.some(request => request.state === 'prepared' && request.imported !== true)) {
        for (const request of state.requests) if (request.state === 'prepared' && request.imported !== true) request.state = 'not-sent';
        await save(); // The send boundary always persists "unknown" before calling the wallet.
      }
      requests(state);
      if (!state.backupSaved || !element('saved').checked) throw new Error('Save your encrypted storage backup and acknowledge it before paying.');
      if (pending(state)) throw new Error('Check the pending storage payment before preparing another one.');
      const { block, pin } = await source();
      const codes = await identity(pin);
      const [paused] = await call(POSTAGE, 'paused()', [], pin);
      const [minimumBucket] = await call(POSTAGE, 'minimumBucketDepth()', [], pin);
      if (BigInt('0x' + paused) !== 0n || BigInt('0x' + minimumBucket) > BigInt(BUCKET)) throw new Error('The storage contract is paused or its supported batch parameters changed. No payment was prepared.');
      const [price] = await call(POSTAGE, 'lastPrice()', [], pin);
      const [minimum] = await call(POSTAGE, 'minimumInitialBalancePerChunk()', [], pin);
      const [decimals] = await call(TOKEN, 'decimals()', [], pin);
      const digits = Number(BigInt('0x' + decimals));
      if (digits > 24) throw new Error('Unsupported storage token display.');
      let initial = BigInt('0x' + price) * 7200n * BigInt(days);
      if (initial < BigInt('0x' + minimum)) initial = BigInt('0x' + minimum);
      if (initial <= 0n) throw new Error('Storage price is unavailable.');
      const total = initial * (1n << BigInt(DEPTH));
      word(total);
      const [balance] = await call(TOKEN, 'balanceOf(address)', [word(BigInt(payer))], pin);
      const [allowance] = await call(TOKEN, 'allowance(address,address)', [word(BigInt(payer)), word(BigInt(POSTAGE))], pin);
      if (BigInt('0x' + balance) < total) {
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
      if (Number(element('days').value) !== days || (kind === 'topup' && element('batch').value !== chosenBatch)) throw new Error('Storage choices changed. Review the cost again.');
      const nonce = hex(crypto.getRandomValues(new Uint8Array(32)));
      quote = { kind, payer, owner: state.owner, codes, initial: initial.toString(), total: total.toString(),
        days, nonce, batch: kind === 'topup' ? batch.id : null, block, created: Date.now(),
        approval: BigInt('0x' + allowance) < total };
      const estimatedDays = BigInt('0x' + price) > 0n ? Number(initial * 100n / BigInt('0x' + price) / 7200n) / 100 : days;
      element('cost').textContent = `${kind === 'topup' ? 'Extend storage' : 'New reusable storage batch'}: ${amount(total, digits)} sBZZ on Sepolia, plus wallet-shown gas. Approximately ${estimatedDays} days at the current price; duration changes if the storage price changes. The Chiado moderation fee is separate. No automatic renewal.`;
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
      const [price] = await call(POSTAGE, 'lastPrice()', [], pin);
      const [minimum] = await call(POSTAGE, 'minimumInitialBalancePerChunk()', [], pin);
      let current = BigInt('0x' + price) * 7200n * BigInt(reviewed.days);
      if (current < BigInt('0x' + minimum)) current = BigInt('0x' + minimum);
      if (current !== BigInt(reviewed.initial)) throw new Error('Storage price changed. Refresh and review the new quote.');
      const [allowance] = await call(TOKEN, 'allowance(address,address)', [word(BigInt(payer)), word(BigInt(POSTAGE))], pin);
      const approve = BigInt('0x' + allowance) < BigInt(reviewed.total);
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
          if (BigInt('0x' + values[0]) !== BigInt(q.total) || abiAddress(values[2]) !== state.owner ||
              BigInt('0x' + values[3]) !== BigInt(DEPTH) || BigInt('0x' + values[4]) !== BigInt(BUCKET) || BigInt('0x' + values[5]) !== 1n) {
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
      if (!confirm(`Replace the transaction at nonce ${nonce} for ${payer}? This sends 0 ETH to the same account and costs Sepolia gas. It may replace the original ${request.kind} request. Check its status first if you want that payment to complete.`)) return;
      request.cancelAttempted = true;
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
  async function upload(bytes, reference, checkOnly = false, dispatch = () => {}) {
    const contentAttempt = checkedReference === reference && checkedFile === selectedFile();
    if (!(bytes instanceof Uint8Array) || bytes.length > 262144) throw new Error('File exceeds the browser upload limit.');
    const chunks = [...new Map(bindings.storageChunks(bytes)).entries()];
    if (chunks.at(-1)[0] !== hash(reference)) throw new Error('Upload bytes do not match the prepared reference.');
    return custody.run(async (state, save, live) => {
      if (checkOnly && (pending(state) || volatileRequest)) throw Object.assign(new Error('Check the saved storage payment before continuing.'), { code: 'STORAGE_PAYMENT_REQUIRED' });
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
      if (checkOnly) { live(); return Uint8Array.of(state.uploads?.[reference] ? 1 : 0); }
      state.uploads ??= {};
      state.uploads[reference] = { batch: batch.id, state: 'prepared' };
      await save(); // All indices and timestamps are durable before signing or sending.
      const secret = unhex(state.secret);
      const current = () => { try { live(); return true; } catch { return false; } };
      try {
        const { pushSwarm, readSwarm } = await import('./swarm/read.js');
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
        const readback = await readSwarm(reference, 262144, 10, { isCurrent: current, onStatus: tell });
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
  Object.defineProperty(globalThis, 'swarmUploadBytes', { value: async (...args) => {
    let dispatched = false;
    const file = checkedReference === args[1] && checkedFile === selectedFile() ? checkedFile : undefined;
    ++stateRead;
    clearTimeout(refreshTimer);
    checkedUntil = 0;
    try {
      const result = await upload(args[0], args[1], false, () => { dispatched = true; });
      if (file && file === selectedFile()) {
        uploadedFile = file;
        publishState({ action: 'uploaded', reason: 'Uploaded to Swarm. Exact bytes were read back and verified.', target: 'postage-status' });
      }
      return result;
    }
    catch (error) {
      if (!dispatched) error.code = 'BROWSER_UPLOAD_NOT_SENT';
      tell(/^SWARM_/.test(error?.message || '') ? 'The upload was not confirmed. Keep the original file and storage backup. Retrying reuses its saved stamps; no new storage purchase was made.' : String(error?.message || 'Upload is uncertain. Keep the original file and storage backup.'));
      if (file && file === selectedFile()) {
        checkedUntil = Date.now() + 60000;
        publishState({ action: dispatched ? 'verify' : 'retry-check', reason: dispatched ? `Upload outcome is uncertain. Keep the original file. Check its expected reference ${args[1]} before retrying; saved stamps are retained.` : `No content bytes were sent in this attempt. ${String(error?.message || 'Check storage before continuing.')}`, target: 'postage-status' });
      }
      throw error;
    }
  } });
  Object.defineProperty(globalThis, 'swarmVerifyUpload', { value: async (bytes, reference) => {
    const file = checkedReference === reference && checkedFile === selectedFile() ? checkedFile : undefined;
    try {
      const { readSwarm } = await import('./swarm/read.js');
      const result = await readSwarm(reference, 262144, 10, { isCurrent: () => !file || file === selectedFile(), onStatus: tell });
      if (result.length !== bytes.length || result.some((byte, i) => byte !== bytes[i])) {
        throw Object.assign(new Error('Upload readback does not match the original bytes.'), { code: 'UPLOAD_CONTENT_MISMATCH' });
      }
      if (file && file === selectedFile()) {
        uploadedFile = file;
        publishState({ action: 'uploaded', reason: 'Uploaded to Swarm. Exact bytes were read back and verified.', target: 'postage-status' });
      }
      return result;
    } catch (error) {
      tell('Upload readback could not be verified. Keep the original file and expected reference; no new bytes or payment were sent by this check.');
      if (file && file === selectedFile()) publishState({ action: 'retry', reason: 'The earlier upload remains unverified. An explicit retry sends these same bytes and reuses saved stamps where valid; keep the original file and reference.', target: 'postage-status' });
      throw error;
    }
  } });

  const panel = document.createElement('section');
  panel.className = 'step-card';
  panel.id = 'browser-storage';
  panel.innerHTML = `<h2>Storage for publishing</h2>
<p>Storage uses Sepolia. The moderation fee comes later on Chiado.</p><div class="source-layout"><section class="storage-account"><details id="postage-account-details" open><summary>Storage account and backup</summary>
<div id="postage-password-section"><label for="postage-password">Storage passphrase</label><p id="postage-password-help" class="hint">Use 12–1,024 characters. This protects your storage backup; it is not your MetaMask password or seed phrase. Keep it separately from the downloaded file.</p><input id="postage-password" type="password" autocomplete="off" minlength="12" maxlength="1024" aria-describedby="postage-password-help"></div>
<div class="actions"><button id="postage-create" type="button">Create storage account</button><button id="postage-unlock" type="button" class="secondary">Unlock storage</button><button id="postage-lock" type="button" class="utility">Lock</button></div>
<p id="postage-account-status" role="status" aria-live="polite"></p>
<div class="actions"><button id="postage-backup" type="button" class="secondary">Save encrypted storage backup</button></div>
<p id="postage-backup-status" role="status" aria-live="polite"></p><fieldset id="postage-backup-ack" class="storage-guard" disabled><label class="check"><input id="postage-saved" type="checkbox" disabled>I saved the downloaded backup and can recover its passphrase.</label></fieldset>
<details><summary>Restore storage</summary><p>Keep your draft and original files too. Restored batches can retry saved uploads. New content needs a new batch because an old backup cannot prove that its stamp counters are current. Check your wallet for payments newer than the backup before buying storage again.</p><label for="postage-restore">Encrypted storage backup</label><input id="postage-restore" type="file" accept="application/json"></details>
</details></section><section class="storage-funding"><h3>Storage credit</h3><div id="postage-wallet-slot"></div><button id="postage-wallet" type="button" class="secondary">Use selected wallet on Sepolia</button><p id="postage-network-status" role="status"></p>
<label for="postage-days">Approximate storage days</label><input id="postage-days" type="number" min="1" max="365" value="30">
<div class="actions" id="postage-new-slot"><button id="postage-quote" type="button" class="secondary">Review storage cost</button></div>
<details><summary>Manage storage or renewal</summary><label for="postage-batch">Storage batch</label><select id="postage-batch"></select><button id="postage-extend" type="button" class="secondary">Review renewal cost</button><div id="postage-manage-new"></div></details>
<p id="postage-cost"></p><fieldset id="postage-authorization" class="storage-guard" disabled><button id="postage-pay" type="button" data-primary="true" disabled>Review storage cost first</button></fieldset>
<p id="postage-checkout-status" role="status" aria-live="polite"></p></section></div><p id="postage-status" class="status" role="status" aria-live="polite"></p>
<details><summary>Storage payment recovery</summary><label for="postage-request">Saved storage request</label><select id="postage-request"></select><details><summary>Missing or replacement transaction hash</summary><label for="postage-hash">Transaction hash from wallet activity</label><input id="postage-hash" spellcheck="false"></details><button id="postage-check" type="button" class="secondary">Check storage payment</button><button id="postage-cancel" type="button" class="utility">Cancel uncertain request (Sepolia gas)</button><p>An uncertain payment blocks another storage payment. A confirmed cancellation or replacement at the same nonce can release that block.</p></details>
<button id="postage-return" type="button" class="secondary">Return selected wallet to Chiado</button>`;
  document.getElementById('setup-task').append(panel);
  const action = (id, run) => element(id).addEventListener('click', () => perform(run, id));
  for (const id of ['days', 'batch']) element(id).addEventListener('input', () => {
    quote = undefined;
    element('pay').disabled = true; element('authorization').disabled = true;
    element('cost').textContent = 'Review the cost for the changed storage choices.';
  });
  async function perform(run, id = 'saved') {
    if (busy) { tell('Finish the current storage action first.'); return; }
    busy = true;
    feedback = ['create', 'unlock', 'saved'].includes(id) ? 'account-status' : id === 'backup' ? 'backup-status' : ['wallet', 'return'].includes(id) ? 'network-status' : 'checkout-status';
    const button = element(id);
    const label = button?.textContent;
    const working = ({create:'Creating storage account…',unlock:'Unlocking storage…',backup:'Preparing backup…',wallet:'Checking / switching network…',return:'Checking / switching network…',quote:'Checking storage cost…',extend:'Checking renewal cost…',pay:'Waiting for wallet…',check:'Checking payment…'})[id] || 'Working…';
    if (button?.tagName === 'BUTTON') { button.disabled = true; button.textContent = working; }
    tell(working);
    ++stateRead;
    checkedUntil = 0;
    publishState({ action: 'wait', reason: 'Storage action in progress. Your selected file is kept.', target: 'postage-status' });
    panel.setAttribute('aria-busy', 'true');
    try { await run(); }
    catch (error) { tell(error?.name === 'OperationError' ? 'The storage backup could not be unlocked. Check the passphrase and file.' : String(error?.message || 'Storage operation failed. Keep your backup.')); }
    finally {
      busy = false; panel.removeAttribute('aria-busy');
      if (button?.tagName === 'BUTTON' && button.textContent === working) { button.textContent = label; button.disabled = false; }
      if (id === 'pay' && !quote) { element('pay').disabled = true; element('authorization').disabled = true; if (element('pay').textContent === label) element('pay').textContent = 'Review storage state before continuing'; }
      await refreshUploadState(); expireQuote();
      if (['unlock', 'create', 'pay', 'check'].includes(id) && ['upload', 'verify'].includes(uploadState.action) && panel.contains(document.activeElement)) {
        element('account-details').open = false;
        document.getElementById('content-storage-inline').open = false;
        document.getElementById('uploadcontent').focus();
      }
    }
  }
  const password = () => { const value = element('password').value; element('password').value = ''; return value; };
  async function showAccount(owner) {
    await custody.run(async state => { requests(state); element('saved').checked = state.backupSaved === true && state.backupExported === true; element('saved').disabled = !state.backupExported; element('backup-ack').disabled = element('saved').disabled; });
    tell('Storage account unlocked. Your selected file is kept; checking its next step.');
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
    tell(saved ? 'Backup acknowledged. You can review storage costs.' : 'Save and acknowledge your backup before storage payments.');
  }));
  element('restore').addEventListener('change', () => perform(async () => {
    const file = element('restore').files?.[0];
    if (!file || file.size > 16 * 1024 * 1024 + 1024) throw new Error('Choose a supported storage backup.');
    await showAccount(await custody.restore(await file.text(), password()));
  }));
  action('wallet', async () => {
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
  document.getElementById('contentfile').addEventListener('change', () => { uploadedFile = undefined; void refreshUploadState(); });
  const routeObserver = new MutationObserver(() => { void refreshUploadState(); });
  routeObserver.observe(document.getElementById('content-upload-actions'), { attributes: true, attributeFilter: ['data-browser-storage'] });
  routeObserver.observe(document.getElementById('file-route'), { attributes: true, attributeFilter: ['hidden'] });
  document.addEventListener('visibilitychange', () => { if (!document.hidden && !busy) void refreshUploadState(); });
  await refreshUploadState();
}
