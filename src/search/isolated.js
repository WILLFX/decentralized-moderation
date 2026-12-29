// Only the isolated viewer port can supply bytes. Rust authenticates them.
const searchScope = 'weeb3:search:read-v1';
const searchMain = document.getElementById('search-main');
const searchStatus = document.getElementById('boot');
const pending = new Map();
let channel, closed = false, sequence = 0;
function closeSearch() {
    closed = true;
    channel?.close();
    for (const finish of pending.values()) finish(null, 'CANCELLED');
    searchMain.inert = true;
    searchStatus.textContent = 'Search session unavailable. Reopen Search in the approved viewer.';
}
function ask(op, fields, current) {
    if (closed || !current()) return Promise.reject(Error('CANCELLED'));
    if (pending.size >= 8) return Promise.reject(Error('SWARM_READ_BUSY'));
    const id = ++sequence;
    return new Promise((resolve,reject)=>{
        const deadline = performance.now() + (op === 'read' ? 125000 : 15000);
        const timer = setInterval(()=>{
            if (!current()) finish(null,'CANCELLED');
            else if (performance.now() >= deadline) finish(null,'SWARM_READ_TIMEOUT');
        },250);
        function finish(result,error) {
            clearInterval(timer);
            pending.delete(id);
            if (error || !current()) reject(Error(error || 'CANCELLED'));
            else resolve(result);
        }
        pending.set(id,finish);
        try { channel.postMessage({id,op,...fields}); }
        catch { finish(null,'SWARM_READ_FAILED'); }
    });
}
async function startSearch(event) {
    if (channel || !await trustedViewer(event,searchScope) || channel || closed) return;
    clearTimeout(startup);
    channel = event.ports[0];
    channel.onmessageerror = closeSearch;
    channel.onmessage = ({data})=>{
        if (data?.revoked) return closeSearch();
        pending.get(data?.id)?.(data.result,data.error && 'SWARM_READ_FAILED');
    };
    const payload = document.getElementById('verified-module');
    const challenge = crypto.randomUUID();
    const grant = await ask('open',{ticket:payload.dataset.ticket,challenge},()=>!closed);
    if (grant?.scope !== searchScope || grant.network !== 10 || grant.challenge !== challenge ||
        JSON.stringify(grant.capabilities) !== '["swarm.raw.verified-v1"]' ||
        !(grant.guidelines instanceof Uint8Array) || grant.guidelines.length > 262144) throw Error('Invalid grant');
    payload.remove();
    Object.defineProperty(globalThis,'swarmReadBytes',{value:async (reference,limit,network,options)=>{
        if (network !== 10 || !Number.isInteger(limit) || limit < 1 || limit > 262144 ||
            !/^(0x)?[0-9a-f]{64}$/i.test(reference)) throw Error('INVALID_SWARM_READ');
        const bytes = await ask('read',{ref:reference.replace(/^0x/i,'').toLowerCase()},options.isCurrent);
        if (!(bytes instanceof Uint8Array) || !bytes.length || bytes.length > limit) throw Error('INVALID_SWARM_READ');
        return bytes;
    }});
    start_isolated_search(event,grant.guidelines);
    searchMain.inert = false;
    searchMain.removeAttribute('aria-busy');
}
const startup = setTimeout(closeSearch,20000);
addEventListener('message',event=>startSearch(event).catch(closeSearch));
addEventListener('pagehide',closeSearch,{once:true});
