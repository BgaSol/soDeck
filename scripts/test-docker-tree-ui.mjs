import assert from 'node:assert/strict';
import fs from 'node:fs';import path from 'node:path';import {createServer} from 'node:http';import {fileURLToPath} from 'node:url';
import {chromium} from 'playwright';import {packageRoot,context,until} from './docker-process.mjs';import {readTestThemeTokens} from './test-theme-tokens.mjs';
export async function verifyDockerTreeUI(){
  const root=packageRoot(),container='a'.repeat(64),image='sha256:'+'b'.repeat(64),network='c'.repeat(64),calls=[],errors=[];
  const rootPath='/home/deploy/.local/share/docker/中文 '+ 'data-root/'.repeat(12);
  let snapshot={kind:'browser',scopeEpoch:'1',context,endpoint:'unix:///var/run/docker.sock',engine:{id:'engine',name:'prod-shanghai',version:'26.1',arch:'arm64',dockerRootDir:rootPath},revision:'1',nextIntent:'1',state:'ready',busy:false,paused:false,observedAt:Date.now(),navigation:{schemaVersion:2,expandedKeys:['engine','category:container'],status:'all',health:'all',group:true,offset:0},indexes:Object.fromEntries(['container','image','network','volume'].map(k=>[k,{phase:'ready',revision:'1',complete:true,count:1}]))};
  let observationRevision="1",collectionGate,snapshotGate,navigationGate,mountPrefix="/srv/中文 ";let extras=0,treeStates={},hiddenKinds=new Set(),stateNodes=[],subscriptions=0,unsubscriptions=0;
  const make=(key,parent,depth,type,label,extra={})=>({key,parent,depth,type,label,meta:'',expandable:['engine','category','group','resource'].includes(type),...extra});
  function projection(){const nav=snapshot.navigation;const expanded=new Set(nav.expandedKeys||[]),query=nav.query||'',open=k=>query||expanded.has(k);const nodes=[make('engine','',0,'engine','prod-shanghai',{expanded:!!open('engine')}),make('docker-root','engine',1,'root','Docker Root',{meta:snapshot.engine?.dockerRootDir?'自定义远端路径':'未读取',expandable:false})];
    nodes.push(make('tool:connection','engine',1,'tool','连接设置',{expandable:true}),make('tool:tasks','engine',1,'tool','任务',{expandable:true}),make('tool:pull','engine',1,'tool','拉取公开镜像',{expandable:true}));
    if(open('engine'))for(const kind of ['container','image','network','volume']){const category='category:'+kind;nodes.push(make(category,'engine',1,'category',{container:'容器',image:'镜像',network:'网络',volume:'卷'}[kind],{branchKind:kind,expanded:!!open(category),meta:kind==='container'?'1 个 · 1 运行':'1 个'}));if(!open(category)||hiddenKinds.has(kind))continue;
      if(kind==='container'){
        const group='group:container:shop';const show=!query||'shop-api'.includes(query);if(show&&nav.status!=='exited'){if(nav.group)nodes.push(make(group,category,2,'group','shop',{expanded:!!open(group),branchKind:'container',composeProject:'shop',observationRevision:'1',composeLocation:{path:'/srv/shop',pathStyle:'posix',filesystemView:'session-default'}}));
          if(!nav.group||open(group)){const key='container:'+container;nodes.push(make(key,nav.group?group:category,nav.group?3:2,'resource','shop-api',{resource:{kind,id:container},status:'running',health:'healthy',revision:'1',meta:'运行中 · 健康',expanded:nav.inline?.nodeKey===key}));}}
        if(!query)for(let i=0;i<extras;i++)nodes.push(make('extra:'+i,category,2,'resource','extra-'+i,{resource:{kind,id:i.toString(16).padStart(64,'0')},status:'exited',revision:'1'}));
      }else{const id={image,network,volume:'data'}[kind],key=kind+':'+id;nodes.push(make(key,category,2,'resource',{image:'latest',network:'custom-net',volume:'data'}[kind],{resource:{kind,id},revision:'1',canDelete:true,expanded:nav.inline?.nodeKey===key}));}
    }
    const projected=nodes.map(n=>({...n,...treeStates[n.key]})).concat(stateNodes);const offset=Math.min(nav.offset||0,Math.max(0,projected.length-1));return {nodes:projected.slice(offset,offset+40),offset,total:projected.length,nextOffset:offset+40<projected.length?offset+40:null,inlineAnchor:(()=>{const key=nav.inline?.kind==='resource'?nav.inline.nodeKey:nav.inline?'tool:'+nav.inline.kind:'';const index=projected.findIndex(n=>n.key===key);return index<0?null:{index,node:projected[index]};})()};
  }
  const refresh=()=>{snapshot.detail=snapshot.navigation.inline?.resource?{resource:snapshot.navigation.inline.resource,revision:observationRevision,phase:snapshot.indexes.container.phase,generation:observationRevision}:null;snapshot.tree=projection();return structuredClone(snapshot);};refresh();
  const server=createServer((req,res)=>{if(req.url==='/'){res.setHeader('Content-Type','text/html');res.end('<!doctype html><html><body style="margin:0"><iframe style="border:0;width:100vw;height:100vh" src="/ui/index.html"></iframe></body></html>');return;}const file=path.resolve(root,'.'+decodeURIComponent(req.url.split('?')[0]));if(!file.startsWith(root+path.sep)||!fs.existsSync(file)){res.statusCode=404;res.end();return;}res.setHeader('Content-Type',{'.html':'text/html','.js':'text/javascript','.css':'text/css'}[path.extname(file)]||'application/octet-stream');res.end(fs.readFileSync(file));});
  await new Promise(r=>server.listen(0,'127.0.0.1',r));const browser=await chromium.launch({headless:true}),page=await browser.newPage({viewport:{width:320,height:780}});const themes=await readTestThemeTokens(browser);
  page.on('pageerror',e=>errors.push(e.stack||e.message));
  const notify=()=>page.evaluate(({context,revision})=>window.post('viewChanged',{viewId:'docker',context,revision}),{context,revision:snapshot.revision});
  const output=Buffer.from(JSON.stringify({source:'stdout',dataBase64:Buffer.from('拉取完成 · tail').toString('base64')})+'\n');
  await page.exposeFunction('backend',async d=>{calls.push(structuredClone(d));if(d.action==='snapshot'&&snapshotGate){const gate=snapshotGate;snapshotGate=null;await gate;}
    if(d.__method==='data'&&d.op==='processOutput'){
      const start=Number(d.offset),end=Math.min(start+5,output.length);
      return {data:[...output.subarray(start,end)],nextOffset:String(end)};
    }
    if(d.action==='snapshot')return {...refresh(),changeRevision:snapshot.revision};
    if(d.__method==='state'){if(d.op==='unsubscribe'){unsubscriptions++;return {};}if(d.op==='subscribe'){if(!d.acknowledgedRevision)subscriptions++;return {subscriptionId:'sub-'+subscriptions,revision:'1',scope:{connected:true,frozen:false},records:[],leaseMs:60000};}return {};}
    if(d.action==='browser.navigation'){
      snapshot.navigation=d.state;
      const result=structuredClone(refresh());
      if(navigationGate){const gate=navigationGate;navigationGate=null;await gate;}
      return result;
    }
    if(d.action==='browser.locate'){return {found:true,index:7,key:d.resource.kind+':'+d.resource.id,expandedKeys:['engine','category:'+d.resource.kind,...(d.resource.kind==='container'?['group:container:shop']:[])]};}
    if(d.action==='browser.tasks')return {rows:[],total:0,nextOffset:null};
    if(d.action==='browser.object')return {resource:d.resource,revision:'1',scopeEpoch:snapshot.scopeEpoch,observationRevision,aliases:['demo:latest','demo:stable'],relation:{phase:'ready',complete:true,count:d.resource.kind==='container'?0:1},info:d.resource.kind==='container'?{kind:'container',image:'demo/api:latest',imageId:image,status:'running',health:'healthy',counts:{ports:1,mounts:1,networks:1}}:{kind:d.resource.kind,size:100000000,platform:'linux/amd64',driver:'local',scope:'local',mountpoint:'/var/lib/docker/volumes/data/_data',counts:{aliases:d.resource.kind==='image'?2:0}},stats:snapshot.stats};
    if(d.action==='browser.collection'){if(collectionGate)await collectionGate;const entries={ports:[{key:'port',containerPort:'80/tcp',binding:{containerPort:80,protocol:'tcp',hostIp:'0.0.0.0',hostPort:8080},target:{host:'127.0.0.1',port:8080}}],mounts:[{source:mountPrefix+ 'data/'.repeat(15),destination:'/app/data'}],networks:[{name:'shop_default',address:'172.18.0.2',resource:{kind:'network',id:network}}],aliases:['demo:latest','demo:stable'],references:[{label:'shop-api',resource:{kind:'container',id:container}}]};return {resource:d.resource,scopeEpoch:snapshot.scopeEpoch,observationRevision,offset:d.offset,rows:entries[d.collection]||[],total:(entries[d.collection]||[]).length,nextOffset:null};}
    if(d.action==='browser.stats'){snapshot.stats={CPUPerc:'150.5%',MemUsage:'10 MiB / 1 GiB'};observationRevision=String(Number(observationRevision)+1);}
    if(d.action==='operate'||d.action==='resource.operate'){snapshot.nextIntent=String(Number(snapshot.nextIntent)+1);snapshot.operation={action:d.operation,containerId:d.id,resource:d.resource,state:'succeeded',message:'命令成功'};}
    if(d.action==='openTerminal')snapshot.terminal={containerId:d.id,status:'pending'};
    if(d.action==='pull.start'){snapshot.pull={reference:d.reference,state:'unknown',message:'结果未确认'};snapshot.nextIntent=String(Number(snapshot.nextIntent)+1);}
    if(d.action==='connection.test')snapshot.connection={...snapshot.connection,test:{state:'succeeded',config:d.config,target:{endpoint:d.config.endpoint,engineId:'engine',os:'linux',cliPath:d.config.cliPath}}};
    if(d.action==='connection.save')snapshot.connection={...snapshot.connection,config:d.config};
    snapshot.revision=String(Number(snapshot.revision)+1);return refresh();
  });
  await page.addInitScript(({snapshot,tokens})=>{if(window!==top)return;window.mount=snapshot;window.prepared=0;window.flushed=[];window.messages=[];window.candidate=true;window.post=(type,extra={})=>document.querySelector('iframe').contentWindow.postMessage({channel:'sodeck-ui-v2',surfaceId:'surface',type,...extra},'*');addEventListener('message',async e=>{if(e.source!==document.querySelector('iframe')?.contentWindow||e.data?.channel!=='sodeck-ui-v2')return;const m=e.data;window.messages.push(m);if(m.type==='ready')window.post('mount',{locale:{preference:'zh-CN',language:'zh-CN',revision:'1'},data:window.mount,tokens,readOnly:window.candidate,viewId:'docker',context:snapshot.context,capabilities:{clipboard:1,viewRead:true,viewChanged:true}});if(m.type==='prepared'){window.prepared++;if(!window.candidate)window.post('surfaceReady');}if(m.type==='flushed')window.flushed.push(m);if(m.type==='request'){try{const data=await window.backend({...m.params,__method:m.method});window.post('response',{id:m.id,data});}catch(e){window.post('response',{id:m.id,error:{code:-32000,message:e.message,data:e.data}});}}});},{snapshot,tokens:themes.light});
  const row=key=>page.frames()[1].locator('[data-tree-key]').filter({has:page.frames()[1].locator('[data-tree-key="'+key+'"]')});
  fs.mkdirSync('artifacts/docker-ui',{recursive:true});
  async function captureState(state,theme='light',width=200){await page.setViewportSize({width,height:780});await page.evaluate(tokens=>window.post('themeChanged',{tokens}),themes[theme]);await page.waitForTimeout(200);await page.screenshot({path:`artifacts/docker-ui/tree-${state}-${theme}-${width}.png`});await page.setViewportSize({width:320,height:780});await page.evaluate(tokens=>window.post('themeChanged',{tokens}),themes.light);await page.waitForTimeout(200);}
  try{
    await page.goto('http://127.0.0.1:'+server.address().port);const frame=page.frames()[1];
    await frame.locator('[data-tree-key="docker-root"]').waitFor();assert.equal(calls.length,0,'read-only candidate starts no RPCs');
    await page.evaluate(()=>{window.candidate=false;window.post('surfaceReady');});await frame.locator('#refresh:not([disabled])').waitFor();
    await frame.locator('[data-tree-key="tool:connection"]').click();await frame.locator('#connection-mode').waitFor({state:'visible'});await frame.locator('#connection-mode').selectOption('manual');
    await until(async()=>calls.some(d=>d.action==='snapshot'),Boolean);
    await page.waitForTimeout(400);
    const idleCalls=calls.length;
    await page.waitForTimeout(2100);
    assert.equal(calls.length,idleCalls,'idle browser sends no display reads');
    assert(!calls.some(c=>c.action==='browser.tasks'),'a collapsed task panel needs no pages');
    snapshot.revision=String(Number(snapshot.revision)+1);
    await notify();await notify();
    await until(async()=>calls.length,n=>n>idleCalls);
    assert.equal(calls.length,idleCalls+1,'the same change is read only once');
    assert.equal(calls.at(-1).__method,'read');
    await frame.locator('#socket').fill('npipe:////./pipe/dockerDesktopLinuxEngine');await frame.locator('#docker-cli').fill('C:\\Program Files\\Docker\\docker.exe');await page.waitForTimeout(1100);assert.equal(await frame.locator('#docker-cli').inputValue(),'C:\\Program Files\\Docker\\docker.exe');
    await frame.locator('#connection-test').click();await frame.locator('#connection-result').filter({hasText:'连接成功'}).waitFor();await frame.locator('#connection-save').click();await page.waitForFunction(()=>window.messages.some(m=>m.params?.action==='connection.save'));
    await frame.locator('[data-tree-key="group:container:shop"]').click({button:'right'});await frame.getByRole('menuitem',{name:'跟随',exact:true}).click();await page.waitForFunction(()=>window.messages.some(m=>m.params?.action==='compose.follow'));const following=calls.find(d=>d.action==='compose.follow');assert.equal(following.project,'shop');assert.equal(following.observationRevision,'1');assert.deepEqual(following.expectedContext,context);assert.equal(following.engineId,'engine');
    await frame.locator('[data-tree-key="group:container:shop"] .tree-toggle').click();const api=frame.locator('[data-tree-key="container:'+container+'"]');await api.waitFor();await frame.locator('[data-tree-key="group:container:shop"]').focus();await page.keyboard.press('ArrowDown');await api.locator(':scope').evaluate(async e=>{for(let i=0;i<40&&e!==document.activeElement;i++)await new Promise(r=>setTimeout(r,25));if(e!==document.activeElement)throw Error('resource keyboard navigation must move focus');});
    await frame.locator('.details-summary').filter({hasText:'demo/api:latest'}).waitFor();assert.equal(calls.filter(call=>call.action==='browser.collection').length,0,'overview fetches no collections');assert.equal(subscriptions,0,'overview opens no port subscription');
    const tab=name=>frame.locator('[data-details-tab='+name+']');
    await tab('mounts').click();await frame.locator('[data-collection=mounts]').filter({hasText:'/app/data'}).waitFor();assert.deepEqual(calls.filter(call=>call.collection).map(call=>call.collection),['mounts']);
    await tab('ports').click();await frame.locator('#port-tunnels').waitFor({state:'visible'});await page.waitForFunction(()=>window.messages.some(message=>message.method==='state'&&message.params.op==='subscribe'));assert.equal(subscriptions,1);
    await until(async()=>snapshot.navigation.inline?.tab,tab=>tab==='ports');
    const delayed=Promise.withResolvers();
    navigationGate=delayed.promise;
    try{
      await page.evaluate(()=>window.post('flush',{id:'slow-ports',freeze:true}));
      await until(async()=>!navigationGate,Boolean);
      await until(async()=>unsubscriptions,count=>count===1,1000);
      assert.equal(unsubscriptions,1,'Port subscriptions stop before the navigation reply');
      await page.evaluate(()=>window.post('transferCancelled'));
      await until(async()=>subscriptions,count=>count===2);
      await page.waitForFunction(()=>window.flushed.some(f=>f.id==='slow-ports'&&f.error));
    }finally{delayed.resolve();}
    await page.evaluate(()=>window.post('flush',{id:'check-ports',freeze:false}));
    await page.waitForFunction(()=>window.flushed.some(f=>f.id==='check-ports'&&!f.error));
    assert.equal(await page.evaluate(()=>window.flushed.filter(f=>f.id==='slow-ports').length),1);
    await until(async()=>subscriptions-unsubscriptions,count=>count===1);
    await tab('networks').click();
    await frame.locator('[data-collection=networks]').filter({hasText:'172.18.0.2'}).waitFor();
    await until(async()=>subscriptions-unsubscriptions,count=>count===0);
    await tab('mounts').click();assert.equal(calls.filter(call=>call.collection==='mounts').length,1,'returning to a current page reuses its cache');
    await tab('overview').click();assert.equal(await frame.locator('#container,#resource').count(),0,'retired detail pages are absent');
    assert.equal(await frame.locator('.resource-details').count(),1);assert.equal(calls.filter(d=>['openContainer','openResource','openPorts'].includes(d.action)).length,0);
    await frame.locator('[data-inline-action=stop]').click();await frame.locator('#browser-panel').waitFor({state:'visible'});const cancel=frame.locator('#browser-panel button').filter({hasText:'取消'});await cancel.focus();await page.waitForTimeout(1100);assert(await cancel.evaluate(e=>e===document.activeElement),'refresh keeps confirmation input focus');
    await cancel.evaluate(element=>window.__confirmation=element);await tab('mounts').click();assert(await cancel.evaluate(element=>element===window.__confirmation),'switching tabs preserves the confirmation DOM and target');
    await frame.locator('#browser-panel button[type=submit]').click();await page.waitForFunction(()=>window.messages.some(m=>m.params?.action==='operate'));const stop=calls.find(d=>d.action==='operate');assert.equal(stop.id,container);assert.equal(stop.scopeEpoch,'1');assert.deepEqual(stop.expectedContext,context);
    await tab('overview').click();await frame.locator('.details-more summary').click();await frame.locator('[data-inline-action=stats]').click();await frame.locator('.details-stats').filter({hasText:'150.5%'}).waitFor();
    await frame.locator('[data-inline-action=logs]').click();await page.waitForFunction(()=>window.messages.some(m=>m.params?.action==='openLogs'));await frame.locator('[data-inline-action=terminal]').click();await page.waitForFunction(()=>window.messages.some(m=>m.params?.action==='openTerminal'));
    await api.press('Shift+F10');await frame.locator('#tree-menu').waitFor({state:'visible'});await page.keyboard.press('Escape');assert(await api.evaluate(e=>e===document.activeElement));
    await api.press('Shift+F10');await frame.locator('#tree-menu button').filter({hasText:'端口隧道…'}).click();await frame.locator('[data-details-tab=ports][aria-selected=true]').waitFor();
    await tab('ports').press('ArrowRight');assert.equal(await tab('mounts').getAttribute('aria-selected'),'true');await tab('ports').click();await frame.locator('.details-more').evaluate(element=>element.open=false);
    for(const [name,tokens]of Object.entries(themes))for(const width of [200,220,280,320,400,900]){await page.setViewportSize({width,height:780});await page.evaluate(tokens=>window.post('themeChanged',{tokens}),tokens);for(const selected of ['overview','mounts','networks','ports']){await tab(selected).click();await page.waitForTimeout(120);assert(await frame.locator('body').evaluate(e=>e.scrollWidth<=e.clientWidth),'tree '+name+' '+width+' '+selected+' overflow');assert(await frame.locator('.resource-details').evaluate(e=>{const bottom=e.getBoundingClientRect().bottom;return [...document.querySelectorAll('.tree-row')].every(row=>{const top=row.getBoundingClientRect().top;return top<e.getBoundingClientRect().top||top>=bottom-1;});}),'following rows must clear the measured detail panel');await page.screenshot({path:'artifacts/docker-ui/tree-'+selected+'-'+name+'-'+width+'.png'});}}

    await tab('mounts').click();await frame.locator('[data-collection=mounts]').filter({hasText:'/app/data'}).waitFor();
    for(const [theme,tokens]of Object.entries(themes))for(const width of [200,320]){
      await page.setViewportSize({width,height:780});await page.evaluate(tokens=>window.post('themeChanged',{tokens}),tokens);await page.waitForTimeout(100);
      await frame.evaluate(()=>{const box=s=>{const r=document.querySelector(s).getBoundingClientRect();return [r.top,r.height];};window.refreshProbe={base:[...box('header'),...box('footer'),...box('.resource-details')],samples:[],buttons:[...document.querySelectorAll('.details-actions button')],disabled:[...document.querySelectorAll('.details-actions button')].map(n=>n.disabled)};window.refreshProbe.frame=()=>{const p=window.refreshProbe;p.samples.push({boxes:[...box('header'),...box('footer'),...box('.resource-details')],disabled:p.buttons.map(n=>n.disabled),connected:p.buttons.every(n=>n.isConnected),text:document.querySelector('[data-collection=mounts] .details-items').textContent});p.raf=requestAnimationFrame(p.frame);};window.refreshProbe.raf=requestAnimationFrame(window.refreshProbe.frame);});
      for(let cycle=0;cycle<2;cycle++)for(const phase of ['loading','ready']){
        snapshot.refresh={active:phase==='loading',manual:false};snapshot.indexes.container.phase=phase;treeStates['category:container']={loading:phase==='loading'};snapshot.revision=String(Number(snapshot.revision)+1);refresh();
        await notify();await page.waitForTimeout(100);
      }
      const result=await frame.evaluate(()=>{const p=window.refreshProbe;cancelAnimationFrame(p.raf);return {base:p.base,samples:p.samples,disabled:p.disabled};});
      assert(result.samples.length>2);
      for(const sample of result.samples){assert.deepEqual(sample.disabled,result.disabled,'automatic reading preserves action availability');assert(sample.connected,'refresh preserves button identity');assert(sample.text.includes('/app/data'),'refresh keeps the displayed collection');assert(sample.boxes.every((value,index)=>Math.abs(value-result.base[index])<1),'refresh does not move or resize existing content: '+theme+' '+width);}
    }
    await page.setViewportSize({width:320,height:780});await page.evaluate(tokens=>window.post('themeChanged',{tokens}),themes.light);await page.waitForTimeout(100);
    const selectedText=await frame.locator('.details-mount>div:first-child .mono').evaluate(element=>{const selection=getSelection(),range=document.createRange();range.selectNodeContents(element);selection.removeAllRanges();selection.addRange(range);return selection.toString();});mountPrefix='/srv/updated ';
    let releaseCollection;collectionGate=new Promise(resolve=>releaseCollection=resolve);observationRevision=String(Number(observationRevision)+1);snapshot.revision=String(Number(snapshot.revision)+1);refresh();const collectionReads=calls.filter(c=>c.collection==='mounts').length;
    await frame.evaluate(()=>dispatchEvent(new CustomEvent('sodeck:settingsChanged')));
    await page.waitForFunction(before=>window.messages.filter(m=>m.params?.collection==='mounts').length>before,collectionReads);
    assert((await frame.locator('[data-collection=mounts] .details-items').textContent()).includes('/app/data'),'new observation waits for its page without clearing the previous page');
    collectionGate=null;releaseCollection();await page.waitForTimeout(150);
    assert.equal(await frame.evaluate(()=>getSelection().toString()),selectedText,'updated data cannot replace text in the active selection');
    await frame.evaluate(()=>getSelection().removeAllRanges());await frame.locator('[data-collection=mounts] .details-items').filter({hasText:'/srv/updated'}).waitFor();
    assert(await frame.locator('#cancel').isHidden(),'background refresh never inserts a cancel button');
    let releaseSnapshot;snapshotGate=new Promise(resolve=>releaseSnapshot=resolve);const beforeSnapshot=calls.filter(c=>c.action==='snapshot').length;
    await frame.evaluate(()=>dispatchEvent(new CustomEvent('sodeck:settingsChanged')));await page.waitForFunction(before=>window.messages.filter(m=>m.params?.action==='snapshot').length>before,beforeSnapshot);
    await frame.evaluate(()=>dispatchEvent(new CustomEvent('sodeck:contextChanged')));await page.waitForFunction(before=>window.messages.filter(m=>m.params?.action==='snapshot').length>before+1,beforeSnapshot);releaseSnapshot();await page.waitForTimeout(150);
    await frame.locator('[data-tree-key="group:container:shop"] .tree-toggle').click();await api.click();await tab('mounts').click();await frame.locator('[data-collection=mounts]').filter({hasText:'/app/data'}).waitFor();
    await tab('mounts').click();await page.evaluate(()=>window.post('flush',{id:'detail-save',freeze:true}));await page.waitForFunction(()=>window.flushed.some(f=>f.id==='detail-save'));assert.equal(snapshot.navigation.inline.tab,'mounts');
    const prepared=await page.evaluate(()=>window.prepared);await page.evaluate(data=>{window.candidate=true;window.post('unmount');window.mount=data;window.post('mount',{locale:{preference:'zh-CN',language:'zh-CN',revision:'1'},data,tokens:{},readOnly:true,viewId:'docker',context:data.context,capabilities:{clipboard:1,viewRead:true,viewChanged:true}});},structuredClone(snapshot));await page.waitForFunction(before=>window.prepared>before,prepared);await frame.locator('[data-details-tab=mounts][aria-selected=true]').waitFor();const candidateCalls=calls.length;await page.waitForTimeout(1100);assert.equal(calls.length,candidateCalls,'restored candidate must not read collections or subscribe');
    await page.evaluate(()=>{window.candidate=false;window.post('surfaceReady');});await frame.locator('[data-collection=mounts]').filter({hasText:'/app/data'}).waitFor();assert.equal(await tab('mounts').getAttribute('aria-selected'),'true','active remount restores the saved tab');
    await page.setViewportSize({width:320,height:780});await tab('overview').click();await frame.locator('.details-summary [data-inline-action=locate]').click();await page.waitForFunction(()=>window.messages.some(m=>m.params?.action==='browser.locate'&&m.params?.resource?.kind==='image'));const imageRow=frame.locator('[data-tree-key="image:'+image+'"]');await imageRow.waitFor();await frame.locator('.details-summary').filter({hasText:'linux/amd64'}).waitFor();assert.equal(await frame.locator('.resource-details').count(),1,'another resource replaces the inline controller');
    await frame.locator('.details-reference').filter({hasText:'shop-api'}).click();await frame.locator('.details-summary').filter({hasText:'demo/api:latest'}).waitFor();
    await frame.locator('#query').fill('shop');await api.waitFor();await frame.locator('#query').fill('');assert.equal(calls.filter(d=>d.action==='openContainer').length,0);
    await frame.locator('[data-tree-key="tool:pull"]').click();await frame.locator('#browser-input').fill('registry:5000/team/api');await frame.locator('#browser-panel button[type=submit]').click();await frame.locator('#browser-panel').filter({hasText:'registry:5000/team/api:latest'}).waitFor();await frame.locator('#browser-panel button[type=submit]').click();await page.waitForFunction(()=>window.messages.some(m=>m.params?.action==='pull.start'));
    const pulls=calls.filter(d=>d.action==='pull.start').length;await page.waitForTimeout(1100);assert.equal(calls.filter(d=>d.action==='pull.start').length,pulls);
    await frame.locator('[data-tree-key="tool:tasks"]').click();
    await until(async()=>calls.some(c=>c.action==='browser.tasks'),Boolean);
    snapshot.pull={reference:'registry:5000/team/api:latest',processId:'pull-once',state:'succeeded',producedBytes:String(output.length)};
    snapshot.revision=String(Number(snapshot.revision)+1);
    await notify();
    await frame.locator('#pull-output').filter({hasText:'拉取完成 · tail'}).waitFor();
    const reads=calls.filter(d=>d.op==='processOutput');
    assert(reads.length>8,'finish notification drains every remaining output page');
    assert(reads.every((r,i)=>r.id==='pull-once'&&r.offset===String(i*5)&&r.watermark===String(output.length)));
    assert(calls.filter(d=>['browser.locate','browser.collection','browser.object','snapshot','browser.tasks'].includes(d.action)).every(d=>d.__method==='read'));
    extras=700;snapshot.navigation.offset=0;snapshot.revision=String(Number(snapshot.revision)+1);refresh();await notify();await frame.locator('#tree-viewport').evaluate(element=>element.scrollTop=0);await frame.locator('#query').fill('');await frame.locator('[data-tree-key=engine]').focus();await page.keyboard.press('End');await frame.locator('[data-tree-key="category:volume"]').waitFor();assert(await frame.locator('[role=treeitem]').count()<=41,'virtual skeleton plus one pinned anchor stays bounded');
    await frame.locator('#query').dispatchEvent('compositionstart');await page.evaluate(()=>window.post('flush',{id:'ime',freeze:true}));await page.waitForFunction(()=>window.flushed.some(f=>f.id==='ime'));assert((await page.evaluate(()=>window.flushed.find(f=>f.id==='ime'))).error);await frame.locator('#query').dispatchEvent('compositionend');
    await page.evaluate(()=>window.post('flush',{id:'save',freeze:true}));await page.waitForFunction(()=>window.flushed.some(f=>f.id==='save'));const before=calls.length;await page.waitForTimeout(1200);assert.equal(calls.length,before,'frozen source stops display polling');
    assert.deepEqual(errors,[]);console.log('Docker inline tree: all resource kinds, actions, fixed targets, connection drafts, focus, virtual skeleton, three themes, IME and page boundary passed.');
  }catch(error){fs.mkdirSync('artifacts/docker-ui',{recursive:true});await page.screenshot({path:'artifacts/docker-ui/tree-failure.png'});console.error('Tree page errors:',errors);console.error('Last requests:',calls.slice(-4));throw error;}finally{await browser.close();await new Promise(r=>server.close(r));}
}
if(process.argv[1]&&fileURLToPath(import.meta.url)===path.resolve(process.argv[1]))await verifyDockerTreeUI();
