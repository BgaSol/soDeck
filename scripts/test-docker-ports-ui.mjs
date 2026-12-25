import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {createServer} from 'node:http';
import {chromium} from 'playwright';
import {packageRoot,context,until} from './docker-process.mjs';
import {readTestThemeTokens} from './test-theme-tokens.mjs';
export async function verifyDockerPortsUI(){
  const root=packageRoot(),producer={kind:'plugin',pluginId:'sodeck.network-proxy',pluginInstanceId:'network-instance',viewId:'manager'};
  const target={host:'127.0.0.1',port:8080},binding={containerPort:80,protocol:'tcp',hostIp:'0.0.0.0',hostPort:8080};
  let ready=true,serviceAt,subscription,rules=[],subscriptions=0,unsubscriptions=0,copy='',mutations=[],capabilities={tcpEnsure:[1,2],ruleCheck:[1]};
  let snapshot={kind:'container',context,containerId:'a'.repeat(64),endpoint:'unix:///var/run/docker.sock',engine:{id:'engine',name:'Engine'},revision:'1',state:'ready',status:'running',busy:false,portsLoaded:true,observationRevision:'1',navigation:{section:'ports'}};
  const portRows=[{key:'binding',containerPort:'80/tcp',hostPort:8080,addressScope:'all',bindings:[binding,{...binding,hostIp:'::'}],targets:[target,{host:'::1',port:8080}]},{key:'udp',containerPort:'53/udp',binding:null,target:null,reason:'当前快捷隧道仅支持 TCP'},{key:'unpublished',containerPort:'3306/tcp',binding:null,target:null,reason:'此端口未发布到服务器，暂不支持快捷创建'}];
  const rule=id=>({version:1,rule:{id,revision:1,type:'tcpForward',name:'Docker · 服务 '+id,bind:{host:'127.0.0.1',port:0},target},run:null});
  const record=(topic,key,value)=>({topic,key,value,present:true,revision:'1',producer});
  const records=()=>[record('network.tunnelService.v1','current',{version:1,ready,publishState:'synced',observedAt:serviceAt??Date.now(),capabilities}),...rules.map(r=>record('network.tunnelRules.v1',r.rule.id,r))];
  const server=createServer((req,res)=>{if(req.url==='/'){res.setHeader('Content-Type','text/html');res.end('<!doctype html><html><body style="margin:0"><iframe title="端口隧道" style="width:100vw;height:100vh;border:0" src="/ui/ports-test.html"></iframe></body></html>');return;}if(req.url==='/ui/ports-test.html'){res.setHeader('Content-Type','text/html');res.end(`<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="shared.css"><link rel="stylesheet" href="style.css"><link rel="stylesheet" href="resource-details.css"></head><body><section id="port-tunnels"></section><script src="locales.js"></script><script src="sdk/index.js"></script><script src="dom-update.js"></script><script src="sdk/clipboard.js"></script><script type="module">import {PortController} from './ports.js';let snapshot,mount;const root=document.getElementById('port-tunnels');const controller=window.controller=new PortController(root,data=>sodeck.request('event',data),(text,current)=>sodeckClipboard.writeText(text,current));async function update(){snapshot=await sodeck.request('event',{action:'snapshot'});const page=await sodeck.request('event',{action:'ports.list'});controller.update(page.rows,snapshot,true);}addEventListener('sodeck:mount',e=>{mount=e.detail;snapshot=mount.data;controller.mount(mount);sodeck.prepared();});addEventListener('sodeck:surfaceReady',()=>{controller.enabled(true);void update();});addEventListener('sodeck:visibilityChanged',e=>{controller.update([],snapshot,false);if(e.detail.visible)void update();});addEventListener('sodeck:themeChanged',e=>{for(const[k,v]of Object.entries(e.detail.tokens))document.documentElement.style.setProperty('--'+k,v);});</script></body></html>`);return;}const file=path.resolve(root,'.'+decodeURIComponent(req.url.split('?')[0]));if(!file.startsWith(root+path.sep)||!fs.existsSync(file)){res.writeHead(404);res.end();return;}res.setHeader('Content-Type',{'.js':'text/javascript','.html':'text/html','.css':'text/css'}[path.extname(file)]||'application/octet-stream');res.end(fs.readFileSync(file));});
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));const browser=await chromium.launch({headless:true});const themes=await readTestThemeTokens(browser),page=await browser.newPage({viewport:{width:1100,height:760},reducedMotion:'reduce'}),errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.exposeFunction('mock',async(method,data)=>{
    if(method==='state'){
      if(data.op==='subscribe'){if(!data.acknowledgedRevision)subscription={clientSubscriptionId:data.clientSubscriptionId,subscriptionId:'sub-'+(++subscriptions),context};
        return {subscriptionId:subscription.subscriptionId,revision:data.acknowledgedRevision||'1',scope:{connected:true,frozen:false},records:records(),leaseMs:60000};}
      if(data.op==='unsubscribe'){unsubscriptions++;return {};}
      return {};
    }
    if(method==='clipboard'){if(data.op==='beginWrite'){copy='';return {id:'clipboard'};}if(data.op==='writeChunk')copy+=data.text;return {};}
    if(method==='event'){
      if(['snapshot','resumeInput'].includes(data.action))return snapshot;
      if(data.action==='ports.list')return {rows:portRows,total:3,nextOffset:null};
      if(data.action==='section')return {rows:[],total:0,nextOffset:null};
      if(data.action==='navigation'){snapshot.navigation=data.state;return snapshot;}
      if(data.action.startsWith('tunnel.')){mutations.push(data);snapshot={...snapshot,revision:String(Number(snapshot.revision)+1),tunnel:{status:'pending'}};return snapshot;}
      throw new Error('Unexpected port event: '+data.action);
    }
    return {};
  });
  await page.addInitScript(({snapshot,tokens})=>{if(window!==top)return;window.snapshot=snapshot;window.tokens=tokens;window.post=(type,extra={})=>document.querySelector('iframe').contentWindow.postMessage({channel:'sodeck-ui-v2',surfaceId:'ports',type,...extra},'*');addEventListener('message',async event=>{if(event.source!==document.querySelector('iframe')?.contentWindow||event.data?.channel!=='sodeck-ui-v2')return;const m=event.data;if(m.type==='ready')window.post('mount',{locale:{preference:'zh-CN',language:'zh-CN',revision:'1'},data:window.snapshot,context:window.snapshot.context,tokens:window.tokens,capabilities:{clipboard:1,sharedState:1}});if(m.type==='prepared')window.post('surfaceReady');if(m.type==='request'){try{window.post('response',{id:m.id,data:await window.mock(m.method,m.params)});}catch(e){window.post('response',{id:m.id,error:{code:-32000,message:e.message,data:e.data}});}}});},{snapshot,tokens:themes.light});
  try{
    await page.goto('http://127.0.0.1:'+server.address().port);const frame=page.frames()[1],ports=frame.locator('#port-tunnels');await ports.getByRole('button',{name:'创建隧道',exact:true}).first().waitFor();
    await ports.getByRole('button',{name:'创建隧道',exact:true}).first().click();await until(async()=>mutations.length,n=>n===1);assert.equal(mutations.length,1);assert.deepEqual(mutations[0].expectedBindings,portRows[0].bindings);assert.equal(mutations[0].groupKey,'binding');await ports.getByText('正在核对端口并办理隧道请求…').waitFor();await ports.getByRole('button',{name:'创建隧道',exact:true}).first().dispatchEvent('click');assert.equal(mutations.length,1);
    snapshot={...snapshot,tunnel:{status:'completed',result:{outcome:'accepted'}}};const running=rule('one');running.run={runId:'run-one',rule:running.rule,snapshot:{state:'running',address:{host:'127.0.0.1',port:49152},cleanupComplete:false},released:false,observedAt:Date.now()};running.check={ok:true,runId:'run-one',observedAt:Date.now()};rules=[running];
    const remount=async()=>{await page.evaluate(s=>{window.snapshot=s;window.post('mount',{locale:{preference:'zh-CN',language:'zh-CN',revision:'1'},data:s,context:s.context,tokens:window.tokens,capabilities:{clipboard:1,sharedState:1}});},snapshot);};
    await remount();await ports.getByText('127.0.0.1:49152',{exact:true}).waitFor();await ports.getByRole('button',{name:'复制地址',exact:true}).click();await ports.getByText('入口已复制',{exact:true}).waitFor();assert.equal(copy,'127.0.0.1:49152');await ports.getByRole('button',{name:'详情',exact:true}).first().click();await ports.getByRole('button',{name:'查看隧道',exact:true}).click();await until(async()=>mutations.at(-1)?.revealRule,v=>v==='one');assert.equal(mutations.at(-1).revealRule,'one');
    running.check={ok:false,runId:'run-one',observedAt:Date.now(),failure:{code:'forwardingDenied',message:'SSH 服务器拒绝端口转发'}};
    await remount();await ports.getByText(/隧道已启动.*检查失败：SSH 服务器拒绝端口转发/).waitFor();assert(await ports.getByRole('button',{name:'复制地址',exact:true}).isEnabled());
    snapshot={...snapshot,containerId:'b'.repeat(64),tunnel:null};rules=[rule('one'),rule('two')];await remount();const select=ports.getByRole('combobox');await select.waitFor();await select.selectOption('two');await ports.getByRole('button',{name:'启动隧道',exact:true}).click();await until(async()=>mutations.at(-1)?.selectedRule,v=>v?.id==='two');assert.deepEqual(mutations.at(-1).selectedRule,{id:'two',revision:1});
    snapshot={...snapshot,containerId:'a'.repeat(64),tunnel:null};rules=[running];await remount();await ports.getByRole('button',{name:'复制地址',exact:true}).waitFor();const before=unsubscriptions;await page.evaluate(()=>window.post('visibilityChanged',{visible:false}));await page.waitForFunction(()=>document.querySelector('iframe').contentDocument.querySelector('#port-tunnels').hidden);await until(async()=>unsubscriptions,n=>n>before);assert(unsubscriptions>before);await page.evaluate(()=>window.post('visibilityChanged',{visible:true}));await ports.getByRole('button',{name:'复制地址',exact:true}).waitFor();
    running.rule.target={host:'::1',port:8080};running.run.rule=running.rule;rules=[running];snapshot={...snapshot,tunnel:null};
    await remount();await ports.getByRole('button',{name:'复制地址',exact:true}).waitFor();assert.equal(await ports.locator('.port-row').count(),3,'Dual-stack mapping occupies one row');
    await frame.evaluate(()=>{globalThis.savedClipboard=sodeckClipboard.writeText;sodeckClipboard.writeText=async()=>false;});
    await ports.getByRole('button',{name:'复制地址',exact:true}).click();await ports.getByText('复制失败，可手动复制',{exact:true}).waitFor();
    await frame.evaluate(()=>{sodeckClipboard.writeText=globalThis.savedClipboard;});
    await ports.getByRole('button',{name:'详情',exact:true}).first().click();
    await ports.getByRole('button',{name:'重新检查',exact:true}).click();await until(async()=>mutations.at(-1)?.checkRule,v=>v?.runId==='run-one');
    assert.deepEqual(mutations.at(-1).checkRule,{ruleId:'one',ruleRevision:1,runId:'run-one'});
    snapshot={...snapshot,tunnel:null};running.run.observedAt=Date.now()-16000;await remount();await ports.getByText(/观测已过期/).waitFor();assert.equal(await ports.getByRole('button',{name:'复制地址',exact:true}).count(),0);
    capabilities={};rules=[];snapshot={...snapshot,containerId:'c'.repeat(64),tunnel:null};await remount();await ports.getByText('请升级网络隧道插件以使用新版端口快捷操作。',{exact:true}).waitFor();
    assert(await ports.getByRole('button',{name:'创建隧道',exact:true}).first().isDisabled());
    capabilities={tcpEnsure:[1,2],ruleCheck:[1]};rules=[running];running.run.observedAt=Date.now();snapshot={...snapshot,containerId:'a'.repeat(64)};await remount();await ports.getByRole('button',{name:'复制地址',exact:true}).waitFor();
    fs.mkdirSync('artifacts/docker-ports-ui',{recursive:true});
    for(const [theme,tokens]of Object.entries(themes))for(const width of [1100,360]){await page.setViewportSize({width,height:760});await page.evaluate(tokens=>window.post('themeChanged',{tokens}),tokens);await ports.scrollIntoViewIfNeeded();assert(await ports.evaluate(el=>el.scrollWidth<=el.clientWidth+2),theme+' port rows overflow');await ports.screenshot({path:`artifacts/docker-ports-ui/${theme}-${width}.png`});}
    assert.equal((await ports.getByText('当前快捷隧道仅支持 TCP',{exact:true}).count()),1);assert.equal(errors.length,0,errors.join('\n'));assert(subscriptions>=4);
    const now=Date.now();
    await page.clock.install({time:now});
    await page.clock.pauseAt(now+2000);
    const start=serviceAt=running.run.observedAt=now+2000;
    const mounted=subscriptions;
    await remount();
    await until(async()=>subscriptions,n=>n>mounted);
    const canCopy=async()=>await ports.locator('[data-port-action=copy]:enabled').count()===1;
    await until(canCopy,Boolean);
    await frame.evaluate(()=>{
      const update=controller.region.update.bind(controller.region);
      window.paints=0;
      controller.region.update=(...args)=>{window.paints++;return update(...args);};
    });
    const paints=()=>frame.evaluate(()=>window.paints);
    await page.clock.runFor(5000);
    assert.equal(await paints(),0,'Idle ports must not render on a one-second interval');
    await frame.evaluate(()=>{
      for(let i=0;i<10;i++){
        controller.enabled(true);
        controller.update(controller.rows,{...controller.snapshot,revision:String(i+10)},true);
      }
    });
    assert.equal(await paints(),0,'Unrelated parent snapshots must not redraw stable port rows');
    let revision=1;
    async function publish(changes){
      const data={...subscription,batchId:'ports-'+revision,part:0,parts:1,fromRevision:String(revision),toRevision:String(++revision),changes};
      await page.evaluate(data=>window.post('stateChanged',{data}),data);
      await until(()=>frame.evaluate(()=>controller.projection?.revision),value=>value===data.toRevision);
    }
    serviceAt=start+5000;
    await publish([{op:'put',record:records()[0]}]);
    assert.equal(await paints(),0,'Only service freshness changed');
    await frame.evaluate(()=>document.querySelector('[data-port-action=copy]').click());
    await until(()=>ports.getByText('入口已复制',{exact:true}).count(),n=>n===1);
    await page.clock.runFor(2499);
    assert.equal(await ports.getByText('入口已复制',{exact:true}).count(),1);
    await page.clock.runFor(1);
    assert.equal(await ports.getByText('入口已复制',{exact:true}).count(),0);
    await page.clock.runFor(7499);
    assert(await canCopy());
    await page.clock.runFor(1);
    assert(!await canCopy(),'Provider heartbeat cannot extend a listener observation');
    await ports.getByText(/观测已过期/).waitFor();
    running.run.observedAt=start+16000;
    await publish([{op:'put',record:records()[1]}]);
    assert(!await canCopy(),'A future run is not current');
    await page.clock.runFor(1000);
    assert(await canCopy());
    await page.clock.runFor(4000);
    assert(!await canCopy(),'Service expired independently');
    serviceAt=start+21000;
    await publish([{op:'put',record:records()[0]}]);
    assert(!await canCopy(),'A future service is not current');
    await page.clock.runFor(1000);
    assert(await canCopy());
    await publish([{op:'scope',scope:{connected:true,frozen:true}}]);
    assert(!await canCopy());
    await publish([{op:'scope',scope:{connected:true,frozen:false}}]);
    assert(await canCopy());
    ready=false;
    await publish([{op:'put',record:records()[0]}]);
    assert(!await canCopy(),'Provider readiness changes independently of the rules');
    ready=true;
    await publish([{op:'put',record:records()[0]}]);
    assert(await canCopy());
    const beforeHeartbeat=await paints();
    running.run.observedAt=start+21000;
    await publish([{op:'put',record:records()[1]}]);
    await page.clock.runFor(10000);
    assert.equal(await paints(),beforeHeartbeat,'A new observation moves expiry without repainting at the old deadline');
    copy='';
    await page.clock.setSystemTime(start+40000);
    await frame.evaluate(()=>document.querySelector('[data-port-action=copy]').click());
    await page.evaluate(()=>window.post('resumed'));
    await until(canCopy,value=>!value);
    assert.equal(copy,'','Sleeping past expiry prevents actions before a delayed timer fires');
    const previous=subscriptions;
    await page.evaluate(()=>window.post('connectionChanged',{connected:false}));
    await until(()=>frame.evaluate(()=>!!controller.client),active=>!active);
    serviceAt=running.run.observedAt=start+40000;
    await page.evaluate(()=>window.post('connectionChanged',{connected:true}));
    await until(async()=>subscriptions,n=>n===previous+1);
    await until(canCopy,Boolean);
    await frame.evaluate(()=>{
      controller.copy=()=>new Promise(resolve=>window.finishCopy=resolve);
      document.querySelector('[data-port-action=copy]').click();
      controller.enabled(false);
      window.finishCopy(true);
    });
    assert(await frame.evaluate(()=>!controller.boundaryTimer&&!controller.copiedUntil.size),'A delayed copy cannot restore a timer after freeze');
    const beforeDispose=await paints();
    await frame.evaluate(()=>controller.dispose());
    await page.clock.runFor(300000);
    assert.equal(await paints(),beforeDispose);
    assert.equal(errors.length,0,errors.join('\n'));
    console.log('Docker ports UI passed including independent service and listener expiry, idle, copy feedback, freeze and delayed activation.');
  }catch(error){console.error(errors,await page.frames().at(-1).locator('body').innerText());throw error;}finally{await browser.close();await new Promise(resolve=>server.close(resolve));}
}
