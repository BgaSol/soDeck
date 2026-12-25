import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createServer} from 'vite';
import {chromium} from 'playwright';
assert.equal(spawnSync(process.execPath,['build.mjs'],{cwd:'plugins/terminal',stdio:'inherit',windowsHide:true}).status,0);
const vite=await createServer({server:{host:'127.0.0.1',port:0}});await vite.listen();const url=vite.resolvedUrls.local[0];
const browser=await chromium.launch({headless:true}),page=await browser.newPage({viewport:{width:1000,height:650}}),errors=[];page.on('pageerror',e=>errors.push(String(e)));
page.setDefaultTimeout(10000);
await page.route(url,route=>route.fulfill({contentType:'text/html',body:`<!doctype html><html data-theme="light"><meta charset="utf-8"><style>html,body,iframe{margin:0;width:100%;height:100%;border:0}</style><iframe></iframe><script type="module">
import '/style.css';import {themeTokens} from '/theme.ts';
const iframe=document.querySelector('iframe');const post=m=>iframe.contentWindow.postMessage({channel:'sodeck-ui-v2',surfaceId:'reading-ui',...m},location.origin);
window.saved=[];let offset=0,packet=0,checkpoint={data:[],offset:0,metadata:{}},upload,ui;const acks=new Map(),flushes=new Map();window.writes=[];
const send=(kind,data=[],metadata,at=offset)=>new Promise(resolve=>{const id=++packet;acks.set(id,resolve);post({type:'data',data:{kind,data,metadata,offset:at,packet:id}});});
window.emit=async text=>{const data=new TextEncoder().encode(text);for(let pos=0;pos<data.length;pos+=16384){const slice=Array.from(data.subarray(pos,pos+16384));offset+=slice.length;await send('data',slice);}};
window.flush=()=>new Promise(resolve=>{const id=crypto.randomUUID();flushes.set(id,resolve);post({type:'flush',id,freeze:true});});
window.remount=()=>{window.ready=false;iframe.src='/__terminal__/index.html?restore';};
window.lifecycle=(type,detail={})=>post({type,...detail});
window.theme=theme=>{document.documentElement.dataset.theme=theme;post({type:'themeChanged',tokens:themeTokens()});};
addEventListener('message',event=>{if(event.source!==iframe.contentWindow||event.data?.channel!=='sodeck-ui-v2')return;const m=event.data,p=m.params;
if(m.type==='ready'){post({type:'mount',locale:{preference:'zh-CN',language:'zh-CN',revision:'1'},viewId:'terminal',context:{generation:1},data:{streamId:'stream',initialSize:{cols:80,rows:24},integration:{mode:'auto',token:'reading-test',shell:'bash'},openedContext:{generation:1}},visible:true,tokens:themeTokens()});return;}
if(m.type==='prepared'){post({type:'surfaceReady',readOnly:false});window.ready=true;return;}if(m.type==='flushed'){flushes.get(m.id)?.(m.error);return;}if(m.type!=='request')return;
if(m.method==='data'){
if(p.op==='write'&&window.failWrite){post({type:'response',id:m.id,error:{code:-32000,message:'fixture input rejected',data:{}}});return;}
if(p.op==='attach')void(async()=>{await send('reset',[],{...checkpoint.metadata,ui},checkpoint.offset);for(let pos=0;pos<checkpoint.data.length;pos+=16384)await send('snapshot',checkpoint.data.slice(pos,pos+16384),undefined,checkpoint.offset);await send('restore');await send('caughtUp');})();
if(p.op==='ack'){acks.get(p.packet)?.();acks.delete(p.packet);}if(p.op==='write')window.writes.push(p.data);
if(p.op==='checkpoint'){
  if(p.begin)upload={data:[],offset:p.offset,metadata:p.metadata};
  upload.data.push(...p.data);
  if(p.done){
    if(window.failSave){window.failSave=false;post({type:'response',id:m.id,error:{code:'requestTimeout',message:'transient save failure'}});return;}
    checkpoint=upload;window.saved.push(p.offset);
    if(window.hold){window.release=()=>{window.release=undefined;post({type:'response',id:m.id,data:{}});};return;}
  }
}
if(p.op==='metadata')ui=p.metadata;
}post({type:'response',id:m.id,data:{}});
});iframe.src='/__terminal__/index.html';</script></html>`}));
await page.route(url+'__terminal__/**',route=>{const relative=new URL(route.request().url()).pathname.replace('/__terminal__/','');let body=fs.readFileSync(path.join('plugins/terminal/ui',relative));if(relative==='view.js')body=Buffer.from(`
  const jobs=window.checkpointJobs=new Map();
  let now=0;
  const performance={now:()=>now};
  const setInterval=()=>{window.periodic=true;};
  const setTimeout=(fn,delay)=>{jobs.set(fn,now+delay);return fn;};
  const clearTimeout=fn=>jobs.delete(fn);
  window.advance=ms=>{now+=ms;for(const [fn,due] of [...jobs])if(due<=now){jobs.delete(fn);fn();}};
`+body);if(relative==='reading/view.js')body=Buffer.from(body.toString().replace('const readCheckpoint=', 'window.testReading=model;const readCheckpoint='));if(relative==='vendor/xterm.js')body=Buffer.concat([body,Buffer.from('\n;window.RealTerminal=Terminal;window.Terminal=class extends RealTerminal{constructor(o){super(o);window.testTerminal=this;}};')]);return route.fulfill({contentType:{'.js':'text/javascript','.css':'text/css','.html':'text/html','.woff2':'font/woff2'}[path.extname(relative)]||'application/octet-stream',body});});
const frame=page.frameLocator('iframe'),child=()=>page.frames().find(f=>f.url().includes('/__terminal__/'));
const osc=(kind,id,result)=>'\x1b]633;SODECK;reading-test;reading;1;'+kind+';'+id+(result===undefined?'':';'+result)+'\x07';
const emit=text=>page.evaluate(text=>window.emit(text),text);
const contextMenu=async()=>{await frame.locator('.xterm-helper-textarea').focus();await page.keyboard.press('Shift+F10');await frame.getByRole('menu').waitFor();};
try{
  await page.goto(url);await page.waitForFunction(()=>window.ready);await child().waitForFunction(()=>window.testTerminal.options.fontFamily.includes('SoDeckFont') && window.testTerminal.rows > 24);
  const advance=ms=>child().evaluate(ms=>window.advance(ms),ms);
  const idle=()=>child().waitForFunction(()=>window.checkpointJobs.size===0);
  assert(!await child().evaluate(()=>window.periodic),'The terminal must not check idle history every second');
  await idle();
  await page.evaluate(()=>window.hold=true);
  await emit('tail');
  await advance(9999);
  assert.deepEqual(await page.evaluate(()=>window.saved),[]);
  await advance(1);
  await page.waitForFunction(()=>window.release);
  await emit(' next');
  await page.evaluate(()=>{window.hold=false;window.release();});
  await child().waitForFunction(()=>window.checkpointJobs.size===1);
  await advance(10000);
  await page.waitForFunction(()=>window.saved.length===2);
  assert.deepEqual(await page.evaluate(()=>window.saved),[4,9]);
  await emit('\x1b[');
  await advance(30000);
  await idle();
  assert.equal(await page.evaluate(()=>window.saved.length),2);
  await emit('0m');
  await advance(0);
  await page.waitForFunction(()=>window.saved.length===3);
  await idle();
  // Cancel during the forced save, then receive a final frame while the
  // acknowledgement is pending. There may be no later frame to wake us.
  await emit(' force');
  await page.evaluate(()=>{window.hold=true;window.moving=window.flush();});
  await page.waitForFunction(()=>window.release);
  await page.evaluate(()=>window.lifecycle('transferCancelled'));
  assert(await page.evaluate(()=>window.moving));
  await emit(' after');
  await page.evaluate(()=>{window.hold=false;window.release();});
  await child().waitForFunction(()=>window.checkpointJobs.size===1,undefined,{timeout:1800});
  await page.evaluate(()=>window.failSave=true);
  await advance(10000);
  await child().waitForFunction(()=>window.checkpointJobs.size===1);
  await advance(999);
  assert.equal(await page.evaluate(()=>window.saved.length),4,'transient failure waits before retry');
  await advance(1);
  await page.waitForFunction(()=>window.saved.length===5);
  assert.deepEqual(await page.evaluate(()=>window.saved.slice(-2)),[19,25]);
  await emit('\x1b]633;SODECK;reading-test;ready;'+Buffer.from('/var/log/edge-api').toString('hex')+';'+Buffer.from('/tmp/identity').toString('hex')+'\x07');
  assert.equal(await frame.locator('.reading-directory').textContent(),'/var/log/edge-api','Local directory context does not require shared-state RPC');
  await emit(osc('prompt',0)+'$ '+osc('input',0));
  await frame.locator('.reading-integration').filter({hasText:'Bash'}).waitFor();
  assert.equal(await frame.locator('.reading-navigation').isVisible(),false,'Empty terminals keep only the useful add action');
  assert.equal(await frame.locator('.reading-context').isVisible(),false);
  assert.equal(await frame.locator('.terminal-reading-toolbar').evaluate(n=>n.textContent.includes('暂无标记')||n.textContent.includes('终端历史')),false);
  assert.equal(await frame.locator('.terminal-minimap').evaluate(n=>n.getBoundingClientRect().width),64);
  await frame.locator('.terminal-minimap.is-idle').waitFor();
  const information=frame.locator('.reading-integration');await information.focus();await page.keyboard.press('Enter');
  await frame.locator('.reading-information[open]').waitFor();assert((await frame.locator('.reading-information-text').textContent()).includes('编码：UTF-8'));
  await page.keyboard.press('Escape');assert.equal(await frame.locator('.reading-information').getAttribute('open'),null);assert(await information.evaluate(n=>n===document.activeElement));
  await emit('\x1b]633;SODECK;reading-test;ready;'+Buffer.from('/var/log/'+('long-directory-'.repeat(12))).toString('hex')+';'+Buffer.from('/tmp/identity').toString('hex')+'\x07');
  await information.click();assert((await frame.locator('.reading-information-text').textContent()).includes('long-directory-'.repeat(12)),'Full directory remains available without widening the toolbar');await page.keyboard.press('Escape');
  await emit('\x1b]633;SODECK;reading-test;ready;'+Buffer.from('/var/log/edge-api').toString('hex')+';'+Buffer.from('/tmp/identity').toString('hex')+'\x07');
  fs.mkdirSync('artifacts/terminal-reading',{recursive:true});
  for(const theme of ['light','dark','dopamine']){await page.evaluate(theme=>window.theme(theme),theme);await page.screenshot({path:`artifacts/terminal-reading/${theme}-empty.png`});}
  await page.evaluate(()=>window.theme('light'));
  await emit(osc('prompt',1)+'ops@edge:~$ '+osc('input',1)+'cat app.log\r\n'+osc('start',1)+Array.from({length:160},(_,i)=>`10:12:${String(i%60).padStart(2,'0')}.241  \x1b[${i%7?'32':'33'}m${i%7?'INFO':'WARN'}\x1b[0m  http  GET /api/${i%2?'health':'servers'}  200  ${i+2}ms\r\n`).join('')+osc('end',1,'0')+osc('prompt',2)+'$ '+osc('input',2));
  await child().evaluate(()=>window.testTerminal.scrollToLine(20));
  await frame.locator('.terminal-command-sticky:not([hidden])').waitFor();assert.equal(await frame.locator('.reading-command-title').textContent(),'cat app.log');
  assert.equal(await frame.locator('.reading-context').isVisible(),false,'Only the sticky header displays the current command');
  await frame.getByRole('button',{name:'回到起点',exact:true}).click();assert.equal(await child().evaluate(()=>window.testTerminal.buffer.active.viewportY),0);
  const railMode=mode=>child().waitForFunction(mode=>document.querySelector('#terminal').dataset.scrollRail===mode,mode);
  const nativeRail=frame.locator('.xterm-scrollable-element>.scrollbar.vertical');
  await railMode('minimap');assert.equal(await nativeRail.evaluate(el=>getComputedStyle(el).visibility),'hidden');
  const dimensions=await child().evaluate(()=>[testTerminal.cols,testTerminal.rows,document.querySelector('.xterm-screen').clientWidth]);
  const thumb=frame.getByRole('slider',{name:'终端历史阅读位置'});await thumb.focus();await thumb.press('Home');await thumb.press('PageDown');assert((await child().evaluate(()=>testTerminal.buffer.active.viewportY))>0);
  await frame.locator('.xterm-screen').hover();await page.mouse.wheel(0,300);await child().waitForFunction(()=>testTerminal.buffer.active.viewportY>testTerminal.rows);
  await page.emulateMedia({forcedColors:'active'});await railMode('native');assert.equal(await nativeRail.evaluate(el=>getComputedStyle(el).visibility),'visible');assert.deepEqual(await child().evaluate(()=>[testTerminal.cols,testTerminal.rows,document.querySelector('.xterm-screen').clientWidth]),dimensions,'Visibility does not change terminal columns or screen geometry');
  await page.emulateMedia({forcedColors:'none'});await railMode('minimap');
  await frame.locator('.terminal-minimap').evaluate(el=>el.style.display='none');await railMode('native');await frame.locator('.terminal-minimap').evaluate(el=>el.style.display='');await railMode('minimap');
  assert.equal(await page.evaluate(()=>window.flush()),undefined);await railMode('native');await page.evaluate(()=>window.lifecycle('transferCancelled'));await railMode('minimap');
  await child().evaluate(()=>testTerminal.scrollToLine(0));
  await frame.locator('.reading-marker').first().waitFor();
  const markerStyle=await frame.locator('.reading-marker').first().evaluate(element=>{const style=getComputedStyle(element),svg=getComputedStyle(element.querySelector('svg'));return {border:style.borderTopWidth,background:style.backgroundColor,fill:svg.fill};});
  assert.equal(markerStyle.border,'0px','Reading markers must not inherit native button chrome');assert.equal(markerStyle.background,'rgba(0, 0, 0, 0)');assert.equal(markerStyle.fill,'none');
  const geometry=await child().evaluate(()=>{const marker=document.querySelector('.reading-marker').getBoundingClientRect(),screen=document.querySelector('.xterm-screen').getBoundingClientRect(),host=document.querySelector('#terminal').getBoundingClientRect();return {gutter:screen.left-host.left,gap:screen.left-marker.right};});assert(geometry.gutter>=34&&geometry.gutter<36&&geometry.gap>=8,'Compact markers retain an independent gutter clear of selectable text');
  assert.equal(await frame.getByRole('button',{name:'阅读选项',exact:true}).count(),0);assert.equal(await frame.locator('.terminal-reading-options').count(),0,'Reading options must never cover terminal content');
  await frame.locator('.reading-result').filter({hasText:'已完成'}).waitFor();
  assert.equal(await frame.locator('.terminal-reading-footer').count(),0,'Reading status is part of the single toolbar');
  const toolbarHeight=await frame.locator('.terminal-reading-toolbar').evaluate(element=>element.getBoundingClientRect().height);
  assert(toolbarHeight<=34,`Reading toolbar is compact: ${toolbarHeight}px`);
  assert.equal(await frame.locator('.reading-integration').textContent(),'Bash');
  fs.mkdirSync('artifacts/terminal-reading',{recursive:true});
  for(const theme of ['light','dark','dopamine']){await page.evaluate(theme=>window.theme(theme),theme);await frame.locator('.reading-marker').first().hover();await page.screenshot({path:`artifacts/terminal-reading/${theme}-start.png`});await child().evaluate(()=>window.testTerminal.scrollToLine(20));await frame.locator('.terminal-command-sticky:not([hidden])').waitFor();assert.equal(await frame.locator('.reading-context').isVisible(),false,'Sticky command is not repeated in the toolbar');await page.screenshot({path:`artifacts/terminal-reading/${theme}-sticky.png`});await child().evaluate(()=>window.testTerminal.scrollToLine(0));await frame.locator('.reading-marker').first().waitFor();}
  await page.evaluate(()=>window.theme('light'));
  await frame.getByRole('button',{name:'添加标记',exact:true}).click();
  await child().evaluate(()=>window.testTerminal.scrollToLine(20));await frame.getByRole('button',{name:'上一处',exact:true}).click();assert.equal(await child().evaluate(()=>window.testTerminal.buffer.active.viewportY),0);
  assert.equal(await page.evaluate(()=>window.flush()),undefined);await page.evaluate(()=>window.remount());await page.waitForFunction(()=>window.ready);await child().waitForFunction(()=>window.testTerminal.options.fontFamily.includes('SoDeckFont') && window.testTerminal.rows > 24);
  await child().evaluate(()=>window.testTerminal.scrollToLine(20));await frame.locator('.terminal-command-sticky:not([hidden])').waitFor();assert.equal(await frame.locator('.reading-command-title').textContent(),'cat app.log');
  await page.evaluate(()=>window.lifecycle('transferCancelled'));
  await emit(osc('start',2)+'\r\n'+osc('end',2,'?')+osc('prompt',3)+'$ '+osc('input',3));
  await emit('\x1b]633;SODECK;reading-test;unavailable;fixture\x07');
  assert.equal(await child().evaluate(()=>window.testReading.state().available),false,'Directory and reading observers both receive integration failure');
  await frame.locator('.reading-integration').filter({hasText:'手动标记可用'}).waitFor();await frame.locator('.reading-integration').click();
  assert((await frame.locator('.reading-information-text').textContent()).includes('命令识别暂不可用'));
  await frame.locator('.xterm-helper-textarea').focus();assert.equal(await frame.locator('.reading-information').getAttribute('open'),null,'External focus dismisses terminal details');
  // Live output must never load the plugin-only checkpoint channel.
  await emit('\x1b]633;SODECK-READING;1;begin\x07\x1b]633;SODECK-READING;1;part;7b7d\x07\x1b]633;SODECK-READING;1;end\x07');
  await child().evaluate(()=>window.testTerminal.scrollToLine(20));await frame.locator('.terminal-command-sticky:not([hidden])').waitFor();
  await emit('\x1b[?1049h');await child().waitForFunction(()=>document.querySelector('[aria-label="添加标记"]').disabled);assert.equal(await frame.getByRole('button',{name:'添加标记',exact:true}).isDisabled(),true);
  await emit('\x1b[?1049l');
  const beforeTail=await page.evaluate(()=>window.saved.length);
  await child().waitForFunction(()=>window.checkpointJobs.size===1);
  await advance(10000);
  await page.waitForFunction(count=>window.saved.length>count,beforeTail);
  await idle();
  await contextMenu();
  await frame.getByRole('menuitemcheckbox',{name:/回车辅助标记/}).click();
  assert.equal(await frame.getByRole('menu').count(),0);assert(await frame.locator('.xterm-helper-textarea').evaluate(element=>element===document.activeElement),'Closing a reading action restores terminal input focus');
  const beforeToggle=await page.evaluate(()=>window.saved.length);
  await child().waitForFunction(()=>window.checkpointJobs.size===1);
  await advance(10000);
  await page.waitForFunction(count=>window.saved.length>count,beforeToggle);
  assert(await page.evaluate(()=>window.saved.at(-1)===window.saved.at(-2)),'reading options save at the same output offset');
  await frame.locator('.xterm-helper-textarea').focus();await page.keyboard.press('Enter');await page.waitForFunction(()=>window.writes.length>0);
  await child().waitForFunction(()=>window.testReading.state().entries.some(e=>e.kind==='input'));
  const inputCount=await child().evaluate(()=>window.testReading.state().entries.filter(e=>e.kind==='input').length);
  await page.evaluate(()=>window.failWrite=true);await page.keyboard.press('Enter');await frame.locator('#status').filter({hasText:'fixture input rejected'}).waitFor();assert.equal(await child().evaluate(()=>window.testReading.state().entries.filter(e=>e.kind==='input').length),inputCount);
  await contextMenu();assert.equal(await frame.getByRole('menuitemcheckbox',{name:/回车辅助标记/}).getAttribute('aria-checked'),'true');await frame.getByRole('menuitem',{name:'清除输入标记',exact:true}).click();assert.equal(await child().evaluate(()=>window.testReading.state().entries.filter(e=>e.kind==='input').length),0);await frame.locator('#status').evaluate(element=>element.hidden=true);
  for(const theme of ['light','dark','dopamine']){await page.evaluate(theme=>window.theme(theme),theme);for(const width of [1100,720,540,360,320]){await page.setViewportSize({width,height:650});await child().evaluate(()=>window.testTerminal.scrollToLine(20));await page.waitForTimeout(80);assert(await child().evaluate(()=>document.documentElement.scrollWidth<=innerWidth));assert(await frame.locator('.terminal-reading-toolbar').evaluate(n=>n.scrollWidth<=n.clientWidth&&n.getBoundingClientRect().height<=34),'Toolbar remains one contained row');fs.mkdirSync('artifacts/terminal-reading',{recursive:true});await page.screenshot({path:`artifacts/terminal-reading/${theme}-${width}.png`});}}
  await railMode('minimap');assert.equal(await nativeRail.evaluate(el=>getComputedStyle(el).visibility),'hidden','Compact 40px minimap remains the narrow terminal scroll control');
  await page.setViewportSize({width:1000,height:650});await page.evaluate(()=>window.theme('light'));await emit('\x1b[3J\x1b[2J\x1b[H');
  await emit(osc('prompt',4)+'$ '+osc('input',4)+'pwd\r\n'+osc('start',4)+'/var/log/edge-api\r\n'+osc('end',4,'0')+osc('prompt',5)+'$ '+osc('input',5)+'cat missing.log\r\n'+osc('start',5)+'cat: missing.log: No such file or directory\r\n'+osc('end',5,'1')+osc('prompt',6)+'$ '+osc('input',6));
  await frame.locator('.reading-result.is-error').waitFor();assert.equal(await frame.locator('.reading-result.is-error').textContent(),'退出 1');await page.screenshot({path:'artifacts/terminal-reading/short-and-error.png'});
  await emit(osc('prompt',7)+'$ '+osc('input',7)+'x'.repeat(110)+'\r\n'+osc('start',7));
  await frame.getByRole('button',{name:'x'.repeat(110)+' · 执行中',exact:true}).waitFor();
  const occupied=await child().evaluate(()=>{const row=window.testReading.state().entries.at(-1).start.line,screen=document.querySelector('.xterm-screen').getBoundingClientRect(),top=screen.top+(row-window.testTerminal.buffer.active.viewportY)*(screen.height/window.testTerminal.rows);return [...document.querySelectorAll('.reading-result')].some(element=>Math.abs(element.getBoundingClientRect().top-top)<1);});assert.equal(occupied,false,'Command results never paint over occupied terminal cells');
  await emit(osc('end',7,'0'));
  await page.evaluate(()=>window.lifecycle('settingsChanged',{settings:{definitionToken:'fixture',revision:'1',pageId:'terminal',values:{readingMode:'off'}}}));await frame.locator('.terminal-reading-toolbar').waitFor({state:'hidden'});assert.equal(await frame.locator('#terminal').evaluate(element=>element.classList.contains('has-reading-gutter')),false);
  await page.evaluate(()=>window.lifecycle('settingsChanged',{settings:{definitionToken:'fixture',revision:'2',pageId:'terminal',values:{readingMode:'auto'}}}));await frame.locator('.terminal-reading-toolbar').waitFor({state:'visible'});
  // Captured visible titles never include password-like data that wasn't echoed.
  await emit(osc('prompt',8)+'Password: '+osc('input',8)+'\r\n'+osc('start',8)+'done\r\n'+osc('end',8,'0'));
  assert.equal(await child().evaluate(()=>window.testReading.state().entries.at(-1).title),undefined);
  await child().evaluate(()=>window.testTerminal.scrollToBottom());
  await frame.getByRole('button',{name:'添加标记',exact:true}).click();
  await emit('trim fixture\r\n'.repeat(100100));
  await child().waitForFunction(()=>window.testTerminal.buffer.normal.length>=100000);
  assert.equal(await child().evaluate(()=>window.testReading.positions().length),0,'Trimmed positions disappear rather than pointing to unrelated rows');
  await emit('\x1b[3J\x1b[2J\x1b[H');
  assert.equal(await child().evaluate(()=>window.testReading.positions().length),0);
  assert.deepEqual(errors,[]);console.log('Terminal reading UI passed: shell boundaries, title/sticky/start, bookmarks, checkpoint/remount, live checkpoint rejection, alternate/fallback, input, three themes and narrow layout.');
}finally{await browser.close();await vite.close();}
