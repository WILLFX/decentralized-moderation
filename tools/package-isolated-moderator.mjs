// Assemble the restricted build separately from the standalone site snapshots.
import {readFile,writeFile,mkdir} from 'node:fs/promises';
import {resolve,join} from 'node:path';
import {gzipSync} from 'node:zlib';
import {createHash} from 'node:crypto';
import {createCollectionTar} from './collections.mjs';
import {root,renderStyles,verifySearchVocabulary} from './package-websites.mjs';
const [input,destination,role='moderator',mode='development']=process.argv.slice(2);
if(!['publisher','moderator','search'].includes(role))throw Error('Invalid isolated role');
const publisher=role==='publisher', search=role==='search';
if(!['development','release'].includes(mode))throw Error('Invalid viewer configuration');
// Distribution repository: https://github.com/weeb-3-model-A/weeb-3
const origin=mode==='release'?'https://weeb-3-model-a.github.io':'https://localhost:8080';
if(!input||!destination)throw Error('Expected binding and output directories');
const digest=(data,format='hex')=>createHash('sha256').update(data).digest(format);
const bindings=await readFile(resolve(input,`swarm_${role}.js`),'utf8');
const entry=role==='moderator'?'start_isolated':'start_isolated_'+role;
const binary=await readFile(resolve(input,`swarm_${role}_bg.wasm`));
if(!bindings.includes('export function '+entry+'(')||!bindings.includes('export function modelAOrigin(')||
   !binary.includes(origin)) throw Error('Wrong isolated role or build origin');
if(search)await verifySearchVocabulary(binary);
const source=name=>readFile(join(root,'src',role,name),'utf8');
let storage='';
if(publisher){
    if(!bindings.includes('export function storageStamp('))throw Error('Publisher stamp signer required');
    const vault=(await source('storage-vault.js')).replace(/^export /gm,'');
    const storageModule=(await source('storage.js')).replace(/^import .* from '\.\/storage-vault\.js';/m,'').replace(/^export /gm,'');
    storage=`const {vault,unhex,hex}=(()=>{${vault}\nreturn {vault,unhex,hex};})();\n`+
        `const install=(()=>{${storageModule}\nreturn install;})();\n`;
}
const bridge=await readFile(join(root,'src/browser/isolated.js'),'utf8');
const script=[bindings,bridge,storage,await source('isolated.js')].join('\n').replace(/\r\n?/g,'\n');
const css=renderStyles(await source('style.css'),await readFile(join(root,'src/browser/common.css'),'utf8'))+
    (role==='moderator'?'\n#content-link,#wallet-picker,label[for="wallet-picker"]{display:none!important}':'');
if(/<\/script/i.test(script)||/<\/style/i.test(css))throw Error('Invalid embedded asset');
const connections='https://rpc.chiadochain.net'+(publisher?' https://ethereum-sepolia-rpc.publicnode.com':'');
const policy="default-src 'none'; base-uri 'none'; object-src 'none'; form-action 'none'; worker-src 'none'; img-src blob:; connect-src "+connections+"; script-src 'wasm-unsafe-eval' 'sha256-"+digest(script,'base64')+"'; style-src 'sha256-"+digest(css,'base64')+"'";
const wasm=gzipSync(binary,{level:9});
const name=search?'Search':publisher?'Publish':'Review';
const main=search?(await source('index.html')).match(/<main id="search-main">[\s\S]*?<\/main>/)?.[0]
    ?.replace(/<p id="boot"[^>]*>[^<]*<\/p>/,'').replace('<main ','<main inert aria-busy="true" '):
    '<main id="app" inert aria-busy="true"></main>';
if(!main)throw Error('Missing application body');
const page=Buffer.from(`<!doctype html><html lang="en"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy}"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="referrer" content="no-referrer"><title>Swarm ${name}</title><style>${css}</style></head>
<body><p id="boot" role="status">Opening Swarm ${name}…</p>${main}
<template id="verified-module" data-ticket="${role.toUpperCase()}_SESSION_TICKET">${wasm.toString('base64')}</template><script type="module">${script}</script></body></html>`);
const entries=[{name:'index.html',bytes:page},{name:'MODERATION_GUIDELINES.md',bytes:await readFile(join(root,'MODERATION_GUIDELINES.md'))}];
await mkdir(destination,{recursive:true});
await writeFile(join(destination,role+'-isolated.tar'),createCollectionTar(entries));
const pins=entries.map(({name,bytes})=>[name,bytes.length,digest(bytes)]);
await writeFile(join(destination,role+'-assets.json'),JSON.stringify(pins,null,2)+'\n');
await writeFile(join(destination,role+'-build.json'),JSON.stringify({role,origin,assets:pins,tarSha256:digest(createCollectionTar(entries))},null,2)+'\n');
console.log(pins);
