// Included only in the isolated Moderator bundle, in the binding module scope.
const sessionScope = 'weeb3:moderator:read-v1';
const preview = document.getElementById('app');
const statusLine = document.getElementById('boot');
const payload = document.getElementById('verified-module');
const pendingReads = new Map();
let port, sequence = 0, walletRevision = 0, setWallet, connected = false;
let closed = false;
let journal, lease, refreshJournal, operationRunning = false, reviewed = false, intent;
function journalSnapshot(rows, voter, contracts) {
    if (!Array.isArray(rows) || rows.length !== contracts.length ||
        rows.some((row,i) => !Array.isArray(row) || row.length !== 2 || row[0] !== contracts[i]
            || !(row[1] === null || typeof row[1] === 'string'))) throw Error('INVALID_JOURNAL');
    return {voter, contracts, rows:new Map(rows)};
}
// Rust owns serialization and reconciliation. The shell supplies a fresh snapshot
// under the lock and acknowledges each durable write before Rust continues.
Object.defineProperty(globalThis,'moderatorJournal',{value:Object.freeze({
    async checkWallet(voter) {
        const token = lease;
        if (!token || !connected || journal?.voter !== voter) return false;
        const ok = await request('checkChiado',{token,voter});
        return ok === true && lease === token && journal?.voter === voter;
    },
    async submit(raw,until) {
        const token = lease, contract = intent;
        intent = undefined;
        const tx = JSON.parse(raw);
        if (!token || !contract || !connected || tx.from !== journal?.voter || tx.chainId !== '0x27d8' ||
            (until !== 0 && (!Number.isFinite(until) || Date.now() >= until))) return false;
        const result = await request('submitModerator',{token,contract,tx,until,sentAt:Date.now()});
        if (result?.notSent === true) return false;
        if (result?.rejected === true) throw Object.assign(Error('Declined'),{code:4001});
        if (!/^0x[0-9a-f]{64}$/i.test(result?.hash)) throw Error('REQUEST_UNRESOLVED');
        return result.hash;
    },
    read(contract,voter) {
        if (!journal || journal.voter !== voter || !journal.rows.has(contract)) throw Error('REQUEST_STORAGE_FAILED');
        return journal.rows.get(contract);
    },
    async save(contract,voter,after) {
        const state = journal, token = lease;
        if (!token || !state || voter !== state.voter || !state.rows.has(contract)) throw Error('CONTEXT_CHANGED');
        const ok = await request('journalSave',{token,contract,before:state.rows.get(contract),after});
        if (ok !== true || token !== lease || journal !== state) throw Error('REQUEST_STORAGE_FAILED');
        state.rows.set(contract,after);
        intent = contract;
    },
    async request(name, options, callback) {
        if (name !== 'swarm-moderator-requests-v1' || !options.ifAvailable || !journal) throw Error('LOCK_UNAVAILABLE');
        if (operationRunning) return callback(null);
        operationRunning = true;
        const consent = reviewed;
        reviewed = false;
        const previous = journal;
        const revision = walletRevision;
        let token;
        try {
            const grant = await request('journalAcquire',{consent});
            if (!grant) return await callback(null);
            token = grant.token;
            if (revision !== walletRevision || previous !== journal || typeof token !== 'string' || lease)
                throw Error('CONTEXT_CHANGED');
            journal = journalSnapshot(grant.rows,previous.voter,previous.contracts);
            lease = token;
            await callback({name});
        } finally {
            intent = undefined;
            if (lease === token) lease = undefined;
            try {
                if (token && revision === walletRevision && await request('journalRelease',{token}) !== true)
                    throw Error('LOCK_RELEASE_FAILED');
            } finally { operationRunning = false; }
        }
    }
})});
function invalidateWallet(message) {
    walletRevision++;
    reviewed = false;
    intent = undefined;
    journal = lease = undefined;
    connected = false;
    setWallet?.(null, null);
    const guidance = document.getElementById('wallet-guidance');
    if (guidance) guidance.textContent = '';
    statusLine.textContent = message;
}
function closeSession() {
    if (closed) return;
    closed = true;
    preview.inert = true;
    preview.hidden = true;
    port?.close();
    invalidateWallet('Session closed.');
    for (const request of pendingReads.values()) request.finish(null, 'CANCELLED');
    statusLine.textContent = 'Local review session unavailable. Reopen Moderator in the trusted viewer.';
}
async function disconnectHost() {
    try {
        if (await request('disconnectModerator', {}) !== true) throw Error('INVALID_RESET');
    } catch (error) {
        closeSession();
        throw error;
    }
}
function request(op, fields, current = () => true) {
    if (closed) return Promise.reject(Error('SESSION_CLOSED'));
    if (!current() || pendingReads.size >= 8) return Promise.reject(Error('SWARM_READ_BUSY'));
    const id = ++sequence;
    return new Promise((resolve, reject) => {
        const deadline = performance.now() + (op === 'read' ? 125000 : op === 'connectChiado' || op === 'submitModerator' ? 120000 : 20000);
        const finish = (value, error) => {
            clearInterval(timer);
            pendingReads.delete(id);
            if (error) reject(Error(error));
            else resolve(value);
        };
        const timer = setInterval(() => {
            if (!current()) finish(null, 'CANCELLED');
            else if (performance.now() >= deadline) finish(null, 'SWARM_READ_TIMEOUT');
        }, 250);
        pendingReads.set(id, {finish});
        try { port.postMessage({id, op, ...fields}); }
        catch { finish(null, 'SESSION_CLOSED'); }
    });
}
function acceptSession(event) {
    openSession(event).catch(closeSession);
}
async function openSession(event) {
    if (closed || port || !await trustedViewer(event, sessionScope) || closed || port) return;
    removeEventListener('message', acceptSession);
    clearTimeout(startup);
    port = event.ports[0];
    port.onmessageerror = closeSession;
    port.onmessage = ({data}) => {
        if (closed) return;
        if (!data || typeof data !== 'object' || Array.isArray(data) || 'revoked' in data)
            return closeSession();
        const keys = Object.keys(data).length;
        if ('journalChanged' in data) {
            if (keys !== 2 || typeof data.voter !== 'string' || !/^0x[0-9a-f]{40}$/i.test(data.voter) ||
                !Array.isArray(data.journalChanged)) return closeSession();
            if (journal && data.voter.toLowerCase() === journal.voter && !lease) {
                try {
                    journal = journalSnapshot(data.journalChanged,journal.voter,journal.contracts);
                    refreshJournal();
                } catch { closeSession(); }
            }
            return;
        }
        if ('walletChanged' in data) {
            if (keys !== 1 || data.walletChanged !== true) return closeSession();
            return invalidateWallet('Wallet changed. Reconnect to check your votes and saved requests.');
        }
        if (keys !== 2 || !Number.isSafeInteger(data.id) || data.id < 1 || data.id > sequence ||
            !('result' in data || data.error === true)) return closeSession();
        pendingReads.get(data.id)?.finish(data.result, data.error ? 'RESOURCE_READ_FAILED' : null);
    };
    const challenge = crypto.randomUUID();
    const grant = await request('open', {ticket:payload.dataset.ticket, challenge});
    if (grant?.scope !== sessionScope || grant.challenge !== challenge || grant.network !== 10 ||
        !Array.isArray(grant.capabilities) || grant.capabilities.length !== 4 ||
        grant.capabilities[3] !== 'moderator.chiado-actions-v1' ||
        grant.capabilities[2] !== 'moderator.journal-v1' ||
        grant.capabilities[0] !== 'moderator.vault.cas-v1' || grant.capabilities[1] !== 'swarm.raw.verified-v1' ||
        !(grant.guidelines instanceof Uint8Array) || grant.guidelines.length > 262144 ||
        !(grant.envelope === null || typeof grant.envelope === 'string')) throw Error('INVALID_GRANT');
    Object.defineProperty(globalThis,'swarmReadBytes',{value:async (reference,limit,network,options) => {
        if (network !== 10 || !Number.isInteger(limit) || limit < 1 || limit > 262144 ||
            !/^(0x)?[0-9a-f]{64}$/i.test(reference)) throw Error('INVALID_SWARM_READ');
        options.onStatus('Reading directly from Swarm…');
        const bytes = await request('read',{ref:reference.replace(/^0x/i,'').toLowerCase()},options.isCurrent);
        if (!options.isCurrent()) throw Error('CANCELLED');
        if (!(bytes instanceof Uint8Array) || bytes.length > limit) throw Error('INVALID_SWARM_READ');
        return bytes; // Rust verifies the full reference before use.
    }});
    payload.remove();
    setWallet = start_isolated(event, grant.envelope, grant.guidelines,
        (before,after) => request('store',{before,after}), refresh => {refreshJournal = refresh;});
    preview.inert = false;
    preview.removeAttribute('aria-busy');
    const button = document.getElementById('connect');
    const guidance = document.getElementById('wallet-guidance');
    statusLine.textContent = '';
    document.getElementById('confirm-action').addEventListener('click',event => {
        reviewed = event.isTrusted && navigator.userActivation.isActive && connected && !document.hidden;
        setTimeout(() => { reviewed = false; },0);
    },true);
    button.nextElementSibling.textContent = 'MetaMask account access and Chiado network selection only.';
    let busy = false;
    button.onclick = async event => {
        if (closed || !event.isTrusted || !navigator.userActivation.isActive || busy || button.disabled) return;
        if (!connected && pendingReads.size >= 8) {
            guidance.textContent = 'The viewer is busy reading content. Retry connecting shortly.';
            return;
        }
        busy = true;
        const revision = ++walletRevision;
        guidance.textContent = '';
        try {
            if (connected) {
                invalidateWallet('');
                await disconnectHost();
                return;
            }
            guidance.textContent = 'Check MetaMask for account access and Chiado network selection.';
            const result = await request('connectChiado',{chainId:'0x27d8'});
            if (revision !== walletRevision) return;
            if (result?.error) {
                if (Object.keys(result).length !== 1 || !['GESTURE_REQUIRED','UNAVAILABLE','DECLINED','ADD_CHIADO','RECHECK'].includes(result.error)) return closeSession();
                guidance.textContent = ({DECLINED:'Wallet request declined.', ADD_CHIADO:'Select Chiado (10200) in MetaMask and reconnect.',
                    UNAVAILABLE:'No unambiguous injected MetaMask provider available. Check your wallet and retry.'})[result.error]
                    ?? 'Account or network could not be verified. Reconnect.';
                return;
            }
            if (result?.chainId !== '0x27d8' || Object.keys(result).length !== 2 ||
                typeof result.account !== 'string' || !/^0x[0-9a-f]{40}$/i.test(result.account) ||
                /^0x0{40}$/i.test(result.account)) return closeSession();
            const contracts = isolated_journal_contracts();
            const rows = await request('journalOpen',{contracts});
            if (revision !== walletRevision) return;
            journal = journalSnapshot(rows,result.account.toLowerCase(),contracts);
            if (!setWallet(result.account,result.chainId)) {
                journal = undefined;
                await disconnectHost();
                if (closed || revision !== walletRevision) return;
                guidance.textContent = 'Account check interrupted. Reconnect.';
                return;
            }
            connected = true;
            guidance.textContent = '';
            statusLine.textContent = '';
        } catch (error) {
            if (closed) return;
            // Only an operation failure on the authenticated port is recoverable.
            // A timeout alone cannot establish that the host is still live.
            if (!['RESOURCE_READ_FAILED','SWARM_READ_TIMEOUT','SWARM_READ_BUSY'].includes(error?.message))
                return closeSession();
            if (revision !== walletRevision) return;
            try {
                await disconnectHost();
                if (!closed && revision === walletRevision) {
                    invalidateWallet('');
                    guidance.textContent = 'Wallet or saved requests unavailable. Keep your recovery data. You can read public cases and reconnect to retry.';
                }
            } catch { closeSession(); }
        } finally { busy = false; }
    };
    document.getElementById('profile-version').addEventListener('change', () => {
        invalidateWallet('');
        disconnectHost().catch(closeSession);
    });
}
const startup = setTimeout(() => { removeEventListener('message',acceptSession); closeSession(); },20000);
if (window.origin === 'null' && parent !== window && window.isSecureContext &&
    location.href === 'about:srcdoc' && crypto.subtle && payload.dataset.ticket.length === 36) {
    addEventListener('message', acceptSession);
    addEventListener('pagehide',closeSession,{once:true});
} else closeSession();
