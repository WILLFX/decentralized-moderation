// Frame-local Publisher adapter. Only encrypted authoring bytes and encrypted
// postage envelopes cross the port alongside account-scoped public history.
const publisherScope = 'weeb3:publisher:uploads-v1';
const publisherMain = document.getElementById('app');
const publisherStatus = document.getElementById('boot');
const chiado = '0x27d8', sepolia = '0xaa36a7';
const historyLock = 'swarm-publisher-history-v2', storageLock = 'swarm-publisher-postage-v1';
const authoringKeys = ['swarm-publisher-authoring-v1','swarm-publisher-upload-resume-v1'];
const listeners = new Map(), pending = new Map(), drafts = new Map(), leases = new Map();
let port, sequence = 0, revision = 0, identity, connecting = false, draftKey, closed = false;
let records = new Map();
function invalidate(notify = true) {
    revision++;
    identity = undefined;
    records.clear();
    leases.delete(historyLock);
    if (notify) for (const handler of listeners.get('disconnect') ?? []) handler();
    document.dispatchEvent(new Event('publisher-wallet-changed'));
}
function shutdown() {
    if (closed) return;
    closed = true;
    publisherMain.inert = true;
    port?.close();
    for (const finish of pending.values()) finish(null,true);
    invalidate();
    publisherStatus.textContent = 'Publisher session closed. Reopen it in the trusted viewer.';
}
function callHost(op,fields={}) {
    if (closed || pending.size>=8) return Promise.reject(Error('Publisher session unavailable or busy.'));
    const id = ++sequence;
    return new Promise((resolve,reject)=>{
        const long=['read','publisherPush','publisherConnect','publisherSend','publisherCancelConsent'].includes(op);
        const timer=setTimeout(()=>finish(null,true),long?125000:20000);
        function finish(value,failed) {
            clearTimeout(timer);
            pending.delete(id);
            if (failed) reject(Error('Could not verify the viewer response. Keep your backups.'));
            else resolve(value);
        }
        pending.set(id,finish);
        try { port.postMessage({id,op,...fields}); } catch { finish(null,true); }
    });
}
async function readSwarm(reference,limit,network,{isCurrent,onStatus}) {
    if (network!==10 || !Number.isInteger(limit) || limit<1 || limit>262144 ||
        !/^(0x)?[a-f0-9]{64}$/i.test(reference) || !isCurrent()) throw Error('INVALID_SWARM_READ');
    onStatus('Reading directly from Swarm…');
    const bytes=await callHost('read',{ref:reference.replace(/^0x/i,'').toLowerCase()});
    if (!isCurrent()) throw Error('CANCELLED');
    if (!(bytes instanceof Uint8Array) || bytes.length>limit) throw Error('INVALID_SWARM_READ');
    return bytes;
}
function historySnapshot(rows, account) {
    const contracts=publisher_contracts();
    if (!Array.isArray(rows) || rows.length!==contracts.length || rows.some((row,i)=>
        row[0]!==('swarm-publisher-last-10200-'+contracts[i]+'-'+account.toLowerCase()+'-history') ||
        (row[1]!==null && typeof row[1]!=='string'))) throw Error('Invalid publisher history.');
    return new Map(rows);
}
async function connect(chainId) {
    if (connecting || !navigator.userActivation.isActive || document.hidden ||
        ![chiado,sepolia].includes(chainId)) throw Error('Select the wallet action again.');
    connecting=true;
    // The Chiado request already cleared Rust's payment context before calling us.
    // A storage switch must still invalidate the payment account immediately.
    if (identity) invalidate(chainId !== chiado);
    const epoch=++revision;
    try {
        const result=await callHost('publisherConnect',{chainId});
        if (result.error==='DECLINED') throw Object.assign(Error('Wallet request declined.'),{code:4001});
        if (epoch!==revision || result.chainId!==chainId || !/^0x[0-9a-f]{40}$/i.test(result.account))
            throw Error('Account or network not verified. Check MetaMask and reconnect.');
        if (chainId===chiado) {
            const rows=await callHost('publisherHistory',{contracts:publisher_contracts()});
            if (epoch!==revision) throw Error('Wallet changed.');
            records=historySnapshot(rows,result.account);
        }
        identity=result;
        document.dispatchEvent(new Event('publisher-wallet-changed'));
        return [result.account];
    } finally { connecting=false; }
}
const publisherProvider = Object.freeze({
    on(event,handler) {
        if (!['disconnect','chainChanged','accountsChanged'].includes(event)) throw Error('Unsupported event');
        if (!listeners.has(event)) listeners.set(event,new Set());
        listeners.get(event).add(handler);
    },
    removeListener(event,handler) { listeners.get(event)?.delete(handler); },
    async request({method,params}) {
        if (method==='eth_requestAccounts') return connect(chiado);
        if (method==='eth_sendTransaction' && Array.isArray(params) && params.length===1) {
            const tx=params[0], name=tx.chainId===chiado?historyLock:storageLock;
            const token=leases.get(name);
            if (!token || !identity || tx.chainId!==identity.chainId || tx.from!==identity.account.toLowerCase())
                throw Error('Wallet or payment context changed.');
            const result=await callHost('publisherSend',{name,token,tx});
            if (result?.notSent===true) {
                if (name===historyLock) return false;
                throw Object.assign(Error('No wallet prompt was sent. Review the storage action again.'),{notSent:true});
            }
            if (result?.rejected) throw Object.assign(Error('Wallet declined.'),{code:4001});
            if (!/^0x[0-9a-f]{64}$/.test(result?.hash) || BigInt(result.hash)===0n)
                throw Error('Check this payment before continuing.');
            return result.hash;
        }
        if (!identity || !['eth_chainId','eth_accounts'].includes(method)) throw Error('Wallet request unavailable.');
        const active=identity;
        const result=await callHost('publisherAccount');
        if (identity!==active || result.account!==active.account || result.chainId!==active.chainId)
            throw Error('Wallet changed.');
        return method==='eth_chainId'?active.chainId:[active.account];
    }
});
async function locked(name,operation) {
    if (leases.has(name)) return operation(null);
    const epoch=revision;
    const grant=await callHost('publisherAcquire',{name});
    if (!grant) return operation(null);
    const token=grant.token;
    try {
        if (name===historyLock) {
            if (epoch!==revision || identity?.chainId!==chiado) throw Error('Wallet changed.');
            records=historySnapshot(grant.rows,identity.account);
        }
        leases.set(name,token);
        return await operation({name});
    } finally {
        if (leases.get(name)===token) leases.delete(name);
        if (name===storageLock) postage.intent=undefined;
        if (name!==historyLock || epoch===revision) await callHost('publisherRelease',{name,token});
    }
}
async function persist(key,before,after,name,intent) {
    const token=leases.get(name);
    if (name && !token) throw Error('Write lock unavailable.');
    if (await callHost('publisherSave',{key,before,after,name,token,intent})!==true || (name && leases.get(name)!==token))
        throw Error('Saved data changed or could not be verified. Keep your backup.');
}
const postage={
    async read() {
        const raw=await callHost('publisherVault');
        if (leases.has(storageLock)) postage.before=raw;
        return raw;
    },
    async write(raw) {
        const intent=postage.intent;
        postage.intent=undefined;
        await persist(storageLock,postage.before,raw,storageLock,intent);
        postage.before=raw;
    },
    exclusive(operation) {
        return locked(storageLock,lock=>{
            if (!lock) throw Error('Another tab is using this storage account. Try again after it finishes.');
            return operation();
        });
    }
};
async function loadDraft(key,sealed) {
    const state={sealed,value:null,tail:Promise.resolve()};
    if (sealed!==null) {
        const [iv,data]=sealed.split(':');
        const plain=await crypto.subtle.decrypt({name:'AES-GCM',iv:unhex(iv),additionalData:new TextEncoder().encode(key)},draftKey,unhex(data));
        state.value=new TextDecoder('utf-8',{fatal:true}).decode(plain);
    }
    drafts.set(key,state);
}
const publisherSession=Object.freeze({
    connect,postage,readSwarm,
    onSepolia:()=>identity?.chainId===sepolia,
    storageAccount:()=>identity?.chainId===sepolia ? identity.account : null,
    stageUpload(batch,chunks) {
        if (!leases.has(storageLock)) throw Error('Storage lock unavailable.');
        postage.intent={upload:true,batch,chunks};
    },
    async pushSwarm(data,address,stamp,{isCurrent}) {
        const token=leases.get(storageLock);
        if (!token || !isCurrent()) throw Error('CANCELLED');
        const result=await callHost('publisherPush',{name:storageLock,token,data,address,stamp})
            .catch(()=>{throw Error('SWARM_UPLOAD_UNCONFIRMED');});
        if (!isCurrent() || token!==leases.get(storageLock)) throw Error('CANCELLED');
        if (result!==true) throw Error('SWARM_UPLOAD_UNCONFIRMED');
    },
    confirmCancel({payer,nonce,kind}) {
        return callHost('publisherCancelConsent',{name:storageLock,token:leases.get(storageLock),payer,nonce,kind});
    },
    stageStorage(request,cancel) {
        if (!leases.has(storageLock) || (!cancel && request.state!=='unknown'))
            throw Error('Storage request changed.');
        const {payer,nonce,kind,quote}=request;
        const {owner,initial,total,batch,created}=quote;
        postage.intent={payer,nonce,kind,cancel,owner,initial,total,batch,created,salt:quote.nonce};
    },
    // The sandbox disallows window.confirm. Keep a second explicit decision,
    // within this frame, bound to the active account and history lease.
    confirmRepeat(message) {
        const account = identity, token = leases.get(historyLock);
        if (!token || account?.chainId !== chiado || document.hidden) return false;
        return new Promise(resolve => {
            const dialog = document.createElement('dialog');
            const title = document.createElement('h2');
            title.textContent = 'Confirm another paid review';
            const detail = document.createElement('p');
            detail.textContent = message;
            dialog.setAttribute('aria-label',title.textContent);
            dialog.append(title,detail);
            const finish = approved => {
                clearTimeout(timer);
                document.removeEventListener('publisher-wallet-changed',cancel);
                dialog.remove();
                resolve(approved && identity===account && token===leases.get(historyLock) && !document.hidden);
            };
            const cancel = () => finish(false);
            const timer = setTimeout(cancel,60000);
            document.addEventListener('publisher-wallet-changed',cancel);
            dialog.addEventListener('cancel',cancel);
            for (const [label,approved] of [['Cancel',false],['Continue to wallet',true]]) {
                const button = document.createElement('button');
                button.textContent = label;
                button.onclick = event => finish(event.isTrusted && approved);
                dialog.append(button);
            }
            document.body.append(dialog);
            dialog.showModal();
        });
    },
    confirmDecline() {
        return callHost('publisherConfirmDecline',{name:historyLock,token:leases.get(historyLock)});
    },
    request(name,options,callback) {
        if (name!==historyLock || !options.ifAvailable) throw Error('Unsupported lock');
        return locked(name,callback);
    },
    read(key) {
        if (drafts.has(key)) return drafts.get(key).value;
        if (!records.has(key) || identity?.chainId!==chiado) throw Error('Unknown account history');
        return records.get(key);
    },
    async save(key,raw) {
        const state=drafts.get(key);
        if (state) {
            state.latest=raw;
            state.tail=state.tail.then(async()=>{
                if (state.latest!==raw || state.value===raw) return;
                const iv=crypto.getRandomValues(new Uint8Array(12));
                const bytes=await crypto.subtle.encrypt({name:'AES-GCM',iv,additionalData:new TextEncoder().encode(key)},draftKey,new TextEncoder().encode(raw));
                const sealed=hex(iv)+':'+hex(new Uint8Array(bytes));
                await persist(key,state.sealed,sealed);
                state.sealed=sealed;
                state.value=raw;
            });
            return state.tail;
        }
        const active=records;
        await persist(key,publisherSession.read(key),raw,historyLock);
        if (records!==active) throw Error('Wallet changed.');
        records.set(key,raw);
    }
});
async function startPublisher(event) {
    if (port || !await trustedViewer(event, publisherScope) || port) return;
    clearTimeout(startup);
    port=event.ports[0];
    port.onmessageerror=shutdown;
    port.onmessage=({data})=>{
        if (data?.revoked) return shutdown();
        if (data?.walletChanged) return invalidate();
        pending.get(data?.id)?.(data.result,data.error);
    };
    const payload=document.getElementById('verified-module');
    const challenge=crypto.randomUUID();
    const grant=await callHost('open',{ticket:payload.dataset.ticket,challenge});
    if (grant?.scope!==publisherScope || grant.network!==10 || grant.challenge!==challenge ||
        JSON.stringify(grant.capabilities)!=='["publisher.storage-v1","swarm.raw.verified-v1","publisher.payments-v1","publisher.stamped-push-v1"]' ||
        !(grant.guidelines instanceof Uint8Array) || grant.guidelines.length>262144) throw Error('Invalid session.');
    draftKey=grant.authoring.key;
    // A damaged draft must not prevent recovery of unrelated payment records.
    await Promise.allSettled([loadDraft(authoringKeys[0],grant.authoring.draft),loadDraft(authoringKeys[1],grant.authoring.upload)]);
    payload.remove();
    Object.defineProperties(globalThis,{publisherSession:{value:publisherSession},publisherWallet:{value:publisherProvider},swarmReadBytes:{value:readSwarm}});
    // Reserve consent before asynchronous evidence reads consume user activation.
    const actions=new Map([['approve','approve'],['approve-removal','approve'],['submit','submit'],
        ['submit-removal','remove'],['refund','refund'],['postage-pay','pay'],['postage-cancel','cancel']]);
    document.addEventListener('click',e=>{
        const button=e.target.closest?.('button');
        if (e.isTrusted && button && !button.disabled && navigator.userActivation.isActive &&
            (['publish-description','republish-description'].includes(button.id) ||
            (button.id==='uploadcontent' && ['upload','retry'].includes(globalThis.swarmStorageState?.().action))))
            void callHost('publisherUploadArm').catch(()=>{});
        const action=actions.get(button?.id);
        if (action && identity && e.isTrusted && !button.disabled && navigator.userActivation.isActive)
            void callHost('publisherArm',{action}).catch(()=>{});
    },true);
    start_isolated_publisher(event,grant.guidelines);
    await install({storageChunks,storageHash,storageOwner,storageStamp,storageFunding,storageCall,
        storageIntent,storageTerms,storageProvider:()=>publisherProvider},publisherSession);
    if (closed) return;
    publisherMain.inert=false;
    publisherMain.removeAttribute('aria-busy');
    publisherStatus.textContent='';
}
const startup=setTimeout(shutdown,20000);
if (window.origin==='null' && window.isSecureContext && parent!==window && location.href==='about:srcdoc') {
    addEventListener('message',event=>startPublisher(event).catch(shutdown));
    addEventListener('pagehide',shutdown,{once:true});
} else shutdown();
