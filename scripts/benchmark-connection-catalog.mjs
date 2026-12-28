// Run from the repository root. Synthetic data, no desktop bridge or remote I/O.
import {execFileSync} from 'node:child_process';
import {parseArgs} from 'node:util';
import {createServer} from 'vite';
import {chromium} from 'playwright';

const {values:{full}}=parseArgs({options:{full:{type:'boolean'}}});
const warmup=full?10:5, samples=full?100:30;
const vite=await createServer({server:{host:'127.0.0.1',port:0,strictPort:false}});
await vite.listen();
let browser;
try {
  const url=vite.resolvedUrls.local[0];
  browser=await chromium.launch();
  const page=await browser.newPage({viewport:{width:1100,height:720}});
  const revision=execFileSync('git',['rev-parse','HEAD'],{encoding:'utf8'}).trim();
  console.log(JSON.stringify({revision,platform:process.platform,arch:process.arch,node:process.version,browser:browser.version(),warmup,samples}));
  await page.route(url,r=>r.fulfill({contentType:'text/html',body:`<html lang="zh-CN"><head><meta charset="UTF-8"></head>
    <body><header class="topbar"><div class="app-tab">SoDeck</div></header><main class="workspace"></main>
    <script type="module">
    import {acceptLocale} from '/localization.ts';
    import '/style.css';
    import {ServerManager} from '/servers.ts';
    acceptLocale({preference:'zh-CN',language:'zh-CN',revision:'1'});
    window.ServerManager=ServerManager;
    </script></body></html>`}));
  await page.goto(url);
  await page.waitForFunction(()=>!!window.ServerManager);
  for(const [size,mixed] of [[100,false],[1000,false],[1000,true],[5000,false]]){
    const results=await page.evaluate(async({size,mixed,warmup,samples})=>{
      const frame=()=>new Promise(resolve=>requestAnimationFrame(()=>resolve(performance.now())));
      const host=document.querySelector('main');
      host.replaceChildren();
      const servers=Array.from({length:size},(_,i)=>({
        id:'s'+i,protocol:'ssh',name:'Server '+String(i).padStart(5,'0'),host:'host'+i+'.invalid',port:22,username:'ops',
        authentication:{type:'password',hasSavedSecret:false,hasSessionSecret:false},tagIds:[],route:[],
        createdAt:'2026-01-01T00:00:00Z',updatedAt:'2026-01-01T00:00:00Z'
      }));
      const proxies=[];
      if(mixed){
        proxies.push({id:'p',protocol:'socks5',name:'Proxy',host:'proxy.invalid',port:1080,authentication:{type:'none'}});
        servers.forEach((s,i)=>{
          if(i%3===2)s.route.push({id:'p'+i,kind:'socks5',proxyId:'p'});
          if(i%3)s.route.push({id:'r'+i,kind:'ssh',serverId:'s0'});
        });
      }
      const catalog={schemaVersion:2,revision:1,tags:[],servers,proxies,error:null,canRecover:false};
      const manager=new window.ServerManager(host,console.warn,{read:async()=>catalog});
      const start=performance.now();
      await manager.start();
      const openMs=performance.now()-start;
      const row=host.querySelector('.connection-node[data-id="s0"]:not(.path-node)');
      if(mixed)row.click();
      await document.fonts.ready;
      await frame();await frame();
      const result=[];
      const summary=values=>{
        const sorted=[...values].sort((a,b)=>a-b);
        return {p50:sorted[Math.ceil(samples*.5)-1],p95:sorted[Math.ceil(samples*.95)-1],values};
      };
      for(const hidden of [false,true]){
        // Older revisions only exposed DOM visibility. Keep the workload comparable.
        host.hidden=hidden;
        manager.setVisible?.(!hidden);
        await frame();await frame();
        const sync=[],nextFrame=[];
        const initial=row.querySelector('.node-state').textContent;
        const line=host.querySelector('.tree-lines path');
        for(let i=0;i<warmup+samples;i++){
          const state=(i+Number(hidden))%2?'connected':'disconnected';
          const snapshot=[{attemptId:'a0',serverId:'s0',windowId:'main',state,stage:state,nodeIndex:0,nodeCount:1,
            endpoint:'host0.invalid:22',question:null,context:null,error:null,sentBytes:'0',receivedBytes:'0'}];
          const before=performance.now();
          manager.setConnections(snapshot);
          const elapsed=performance.now()-before;
          if(!hidden && (!row.isConnected||row.querySelector('.node-state').textContent!==(i%2?'已连接':'已断开')))
            throw Error('Incorrect visible target state');
          const untilCallback=await frame()-before;
          if(i>=warmup){sync.push(elapsed);nextFrame.push(untilCallback);}
          await frame();
        }
        if(hidden&&manager.setVisible&&row.querySelector('.node-state').textContent!==initial)throw Error('Hidden target repainted');
        const restore=performance.now();
        host.hidden=false;
        manager.setVisible?.(true);
        const restoreMs=performance.now()-restore;
        if(row.querySelector('.node-state').textContent!==((warmup+samples+Number(hidden))%2?'已断开':'已连接'))throw Error('Incorrect restored state');
        result.push({size,mixed,hidden,openMs,restoreMs,lineRetained:line?.isConnected,
          syncMs:summary(sync),nextFrameCallbackMs:summary(nextFrame)});
      }
      manager.dispose();
      return result;
    },{size,mixed,warmup,samples});
    for(const result of results)console.log(JSON.stringify(result));
  }
} finally {
  await browser?.close();
  await vite.close();
}
