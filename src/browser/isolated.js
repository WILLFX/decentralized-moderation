// The Wasm entry point is inert until Rust verifies this same event and the
// pinned guidelines. Obtain the only accepted parent origin from that build.
let moduleReady;
async function trustedViewer(event, scope) {
    if (!event.isTrusted || event.source !== parent || event.ports.length !== 1 ||
        event.data !== scope || parent === window || window.origin !== 'null' ||
        !isSecureContext || location.href !== 'about:srcdoc') return false;
    if (!moduleReady) {
        const payload = document.getElementById('verified-module');
        const bytes = Uint8Array.from(atob(payload.content.textContent), c => c.charCodeAt(0));
        const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
        moduleReady = __wbg_init({module_or_path:new Response(stream,{headers:{'Content-Type':'application/wasm'}})});
    }
    await moduleReady;
    return event.origin === modelAOrigin();
}
