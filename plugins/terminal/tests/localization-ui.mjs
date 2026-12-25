import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import os from 'node:os';
import {spawnSync} from 'node:child_process';
import {chromium} from 'playwright';
import {packageDomAssets} from '../../../scripts/plugin-dom-assets.mjs';
import {packageMenuAssets} from '../../../scripts/plugin-menu-assets.mjs';

assert.equal(spawnSync(process.execPath,['build.mjs'],{cwd:'plugins/terminal',stdio:'inherit',windowsHide:true}).status,0);
const root=process.cwd(),temporary=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-plugin-localization-'));
await packageDomAssets(temporary);
await packageMenuAssets(temporary);
const browser=await chromium.launch({headless:true});
const errors=[];
const server=http.createServer((req,res)=>{
 if(req.url==='/__fixture.html'){res.setHeader('Content-Type','text/html');res.end('<!doctype html><html><body></body></html>');return;}
 if(req.url==='/__dom.js'){res.setHeader('Content-Type','text/javascript');res.end(fs.readFileSync(path.join(temporary,'ui/dom-update.js')));return;}
 if(req.url==='/__menu.js'){res.setHeader('Content-Type','text/javascript');res.end(fs.readFileSync(path.join(temporary,'ui/text-menu.js')));return;}
 try{const filename=path.resolve(root,'.'+new URL(req.url,'http://localhost').pathname);if(!filename.startsWith(root+path.sep)){res.writeHead(404).end();return;}const extension=path.extname(filename);res.setHeader('Content-Type',({'.js':'text/javascript','.css':'text/css','.html':'text/html','.json':'application/json','.woff2':'font/woff2'})[extension]||'text/plain');res.end(fs.readFileSync(filename));}catch{res.writeHead(404).end();}
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));const origin=`http://127.0.0.1:${server.address().port}`;
const page=await browser.newPage({viewport:{width:900,height:600}});page.on('pageerror',e=>errors.push(String(e)));
const catalogs=plugin=>Object.fromEntries(['zh-CN','en'].map(language=>[language,JSON.parse(fs.readFileSync(`plugins/${plugin}/locales/${language}.json`))]));
async function fixture(plugin,html){
 await page.goto(origin+'/__fixture.html');
 await page.setContent(html);
 await page.addScriptTag({url:origin+'/packages/localization/runtime.js'});
 await page.evaluate(catalogs=>{window.sodeckTranslations=catalogs;window.sodeck={locale:{language:'en'},createTranslator(c){return SoDeckLocalization.createTranslator(c,()=>this.locale.language);},request:async()=>({})};window.changeLanguage=language=>{sodeck.locale={language};dispatchEvent(new CustomEvent('sodeck:localeChanged',{detail:{locale:sodeck.locale}}));};window.SoDeckMotion={observeMotion(){},captureMotion(){return new Map();},settleMotion(){},setMotionText(n,t){n.textContent=t;},revealMotion(){},enterMotion(){},exitMotion(){},animateMotion(){},cancelMotion(){}};},catalogs(plugin));
 await page.addScriptTag({url:origin+`/plugins/${plugin}/${plugin==='terminal'?'ui-src':'ui'}/localization.js`});
}
async function menusFit(){
 await page.waitForFunction(()=>[...document.querySelectorAll('[role="menu"]:not([hidden])')].every(node=>{const r=node.getBoundingClientRect();return getComputedStyle(node).visibility==='visible'&&r.left>=7&&r.top>=7&&r.right<=innerWidth-7&&r.bottom<=innerHeight-7;}));
}
try{
 // File navigation keeps the path field, selected entity and directory cache.
 await fixture('files','<link rel="stylesheet" href="/plugins/terminal/ui/shared.css"><link rel="stylesheet" href="/plugins/files/ui/style.css"><main id="tree" style="height:560px"></main>');
 await page.addScriptTag({url:origin+'/__menu.js'});
 await page.addScriptTag({url:origin+'/plugins/files/ui/tree.js'});
 await page.evaluate(async()=>{
  window.tree=new FileTree(document.querySelector('#tree'),{data:async action=>action==='home'?{path:'/'}:action==='stat'?{path:'/',attrs:{kind:'directory'}}:{entries:[{name:'中文 file.txt',attrs:{kind:'file',size:42}}],more:false},event:async()=>({}),request:async()=>({}),message(){},openFile(){},download(){}});
  await tree.start();tree.selection=new Set(['/中文 file.txt']);tree.render();window.pathField=tree.input;tree.input.value='/typed 中文';tree.input.focus();tree.input.setSelectionRange(2,5);window.cache=tree.nodes;
 });
 assert.equal(await page.getByRole('button',{name:'Home directory',exact:true}).count(),1);
 await page.evaluate(()=>changeLanguage('zh-CN'));
 assert.equal(await page.getByRole('button',{name:'主目录',exact:true}).count(),1);
 assert.deepEqual(await page.evaluate(()=>({same:tree.input===pathField,cache:tree.nodes===cache,value:tree.input.value,selection:[tree.input.selectionStart,tree.input.selectionEnd],selected:[...tree.selection]})),{same:true,cache:true,value:'/typed 中文',selection:[2,5],selected:['/中文 file.txt']});
 await page.evaluate(()=>changeLanguage('en'));
 assert.match(await page.locator('#tree').innerText(),/中文 file.txt/);
 // Keyboard menus retain their actual focused item and Text nodes in both languages.
 await page.evaluate(()=>{tree.selected='/中文 file.txt';tree.tree.focus();});
 await page.keyboard.press('Shift+F10');
 await page.getByRole('menuitem',{name:'Open',exact:true}).waitFor();
 await page.waitForFunction(()=>document.activeElement?.getAttribute('role')==='menuitem');
 await page.evaluate(()=>{window.fileMenu=tree.menu;window.fileItem=document.activeElement;window.fileText=[...fileItem.childNodes].find(n=>n.nodeType===Node.TEXT_NODE);});
 for(const language of ['zh-CN','en']){
  await page.evaluate(language=>changeLanguage(language),language);await menusFit();
  assert.deepEqual(await page.evaluate(()=>({menu:tree.menu===fileMenu,item:document.activeElement===fileItem,text:[...fileItem.childNodes].includes(fileText),selected:[...tree.selection],label:fileItem.textContent,aria:tree.menu.getAttribute('aria-label')})),{menu:true,item:true,text:true,selected:['/中文 file.txt'],label:language==='en'?'Open':'打开',aria:language==='en'?'File actions':'文件操作'});
 }
 await page.keyboard.press('Escape');
 // An open submenu keeps its target, focused action and clipboard state object.
 await page.evaluate(()=>{
  window.pasteState={canPaste:true,intent:'unchanged'};window.pastes=[];tree.transfers={pasteState:async()=>pasteState,paste:(...args)=>pastes.push(args),download(){},mutate(){},upload(){}};
  tree.select(tree.nodes.get('/'),false);tree.tree.focus();
 });
 await page.keyboard.press('Shift+F10');await page.getByRole('menuitem',{name:'New',exact:true}).focus();await page.keyboard.press('ArrowRight');
 await page.waitForFunction(()=>document.activeElement?.closest('.tree-submenu'));
 await page.evaluate(()=>{window.fileSub=document.activeElement.closest('.tree-submenu');window.fileSubItem=document.activeElement;});
 for(const language of ['zh-CN','en']){
  await page.evaluate(language=>changeLanguage(language),language);await menusFit();
  assert.deepEqual(await page.evaluate(()=>({item:document.activeElement===fileSubItem,sub:fileSub.isConnected&&!fileSub.hidden,label:fileSubItem.textContent,aria:fileSub.getAttribute('aria-label'),selected:[...tree.selection]})),{item:true,sub:true,label:language==='en'?'File…':'文件…',aria:language==='en'?'New':'新建',selected:['/']});
 }
 await page.keyboard.press('Escape');await page.getByRole('menuitem',{name:'Paste',exact:true}).click();
 await page.waitForFunction(()=>pastes.length===1);
 assert(await page.evaluate(()=>pastes[0][0]==='/'&&pastes[0][1]===pasteState));
 await page.evaluate(()=>tree.dispose());

 // The real network renderer updates labels while morphdom retains the draft field.
 await fixture('network-proxy','<main id="app"></main><p id="error" hidden></p>');
 await page.addScriptTag({url:origin+'/packages/localization/runtime.js'});
 await page.addScriptTag({url:origin+'/plugins/network-proxy/ui/presentation.js'});
 await page.addScriptTag({url:origin+'/__dom.js'});
 await page.evaluate(()=>{window.sodeck.prepared=()=>{};});
 await page.addScriptTag({url:origin+'/plugins/network-proxy/ui/view.js'});
 await page.evaluate(()=>{
  const data={revision:'1',changeRevision:'1',draft:{id:'draft',revision:0,name:'中文 draft',type:'tcpForward',bind:{host:'127.0.0.1',port:0},target:{host:'db.internal',port:80}},catalog:{rules:[],total:0}};
  sodeck.request=async (method,p)=>method==='read'?{unchanged:true,revision:'1',changeRevision:'1'}:{...data,draft:p.rule};
  dispatchEvent(new CustomEvent('sodeck:mount',{detail:{context:{serverId:'server'},visible:true,readOnly:false,capabilities:{viewRead:true,viewChanged:true},data,tokens:{}}}));
  dispatchEvent(new CustomEvent('sodeck:surfaceReady'));
 });
 await page.getByText('New tunnel',{exact:true}).waitFor();
 await page.locator('[name="name"]').fill('Do not translate 中文');
 await page.evaluate(()=>{window.networkInput=document.querySelector('[name="name"]');networkInput.setSelectionRange(2,6);});
 await page.evaluate(()=>changeLanguage('zh-CN'));
 assert.equal(await page.locator('[name="name"]').inputValue(),'Do not translate 中文');
 assert.deepEqual(await page.evaluate(()=>({same:networkInput===document.querySelector('[name="name"]'),focused:networkInput===document.activeElement,selection:[networkInput.selectionStart,networkInput.selectionEnd]})),{same:true,focused:true,selection:[2,6]});
 await page.getByText('新建隧道',{exact:true}).waitFor();
 await page.evaluate(()=>dispatchEvent(new CustomEvent('sodeck:unmount')));

 // Real xterm: switching language preserves terminal, content, selection and search input.
 await page.route(origin+'/plugins/terminal/ui/vendor/xterm.js',async route=>route.fulfill({contentType:'text/javascript',body:fs.readFileSync('plugins/terminal/ui/vendor/xterm.js','utf8')+'\n;window.RealTerminal=Terminal;window.Terminal=class extends RealTerminal{constructor(o){super(o);window.testTerminal=this;}};'}));
 // Emulate the parent SDK envelopes through postMessage.
 await page.goto(origin+'/plugins/terminal/ui/index.html?localization-test');
 await page.evaluate(()=>{
  let packet=0;const post=message=>window.postMessage({channel:'sodeck-ui-v2',surfaceId:'locale-test',...message},location.origin);
  window.postFrame=post;window.requests=[];
  addEventListener('message',event=>{const m=event.data;if(m?.channel!=='sodeck-ui-v2')return;if(m.type==='request'){requests.push(m);post({type:'response',id:m.id,data:{}});if(m.params?.op==='attach'){for(const kind of ['reset','restore','data','caughtUp'])post({type:'data',data:{kind,packet:++packet,offset:0,data:kind==='data'?Array.from(new TextEncoder().encode('Original 中文 output\r\n')):[],metadata:kind==='reset'?{cols:80,rows:24}:undefined}});}}if(m.type==='prepared')post({type:'surfaceReady'});});
  post({type:'mount',locale:{preference:'en',language:'en',revision:'1'},viewId:'view',viewType:'terminal',context:{serverId:'s',workspaceId:'w',connectionId:'c',generation:1},visible:true,connected:true,tokens:{},data:{streamId:'stream',initialSize:{cols:80,rows:24},integration:{mode:'off'}}});
 });
 await page.waitForFunction(()=>window.testTerminal?.buffer.active.getLine(0)?.translateToString(true).includes('Original'));
 await page.evaluate(()=>{window.beforeTerminal=testTerminal;testTerminal.select(0,0,8);});
 await page.locator('.xterm-helper-textarea').focus();await page.keyboard.press('Control+f');
 await page.locator('.terminal-search input').fill('Original');
 await page.evaluate(()=>postFrame({type:'localeChanged',locale:{preference:'zh-CN',language:'zh-CN',revision:'2'}}));
 await page.waitForFunction(()=>document.documentElement.lang==='zh-CN');
 assert.equal(await page.locator('.terminal-search input').getAttribute('placeholder'),'搜索当前终端历史');
 assert.equal(await page.locator('.terminal-search input').inputValue(),'Original');
 assert(await page.evaluate(()=>testTerminal===beforeTerminal));
 assert.match(await page.evaluate(()=>testTerminal.buffer.active.getLine(0).translateToString(true)),/Original 中文 output/);
 await page.evaluate(()=>postFrame({type:'localeChanged',locale:{preference:'en',language:'en',revision:'3'}}));
 await page.waitForFunction(()=>document.documentElement.lang==='en');
 assert.equal(await page.locator('.terminal-search input').getAttribute('placeholder'),"Search this terminal's history");
 assert(await page.evaluate(()=>testTerminal===beforeTerminal));
 await page.keyboard.press('Escape');
 await page.locator('.xterm-helper-textarea').focus();await page.evaluate(()=>testTerminal.select(0,0,8));await page.keyboard.press('Shift+F10');
 await page.waitForFunction(()=>document.activeElement?.getAttribute('role')==='menuitem');
 await page.evaluate(()=>{window.terminalMenu=document.querySelector('.terminal-menu');window.terminalItem=document.activeElement;window.terminalText=terminalItem.firstChild;window.terminalSelection=testTerminal.getSelection();});
 for(const [language,revision]of [['zh-CN','4'],['en','5']]){
  await page.evaluate(({language,revision})=>postFrame({type:'localeChanged',locale:{preference:language,language,revision}}),{language,revision});
  await page.waitForFunction(language=>document.documentElement.lang===language,language);await menusFit();
  assert.deepEqual(await page.evaluate(()=>({menu:document.querySelector('.terminal-menu')===terminalMenu,item:document.activeElement===terminalItem,text:terminalItem.firstChild===terminalText,selection:testTerminal.getSelection()===terminalSelection,label:terminalText.textContent,aria:terminalMenu.getAttribute('aria-label')})),{menu:true,item:true,text:true,selection:true,label:language==='en'?'Copy':'复制',aria:language==='en'?'Terminal actions':'终端操作'});
 }
 await page.getByRole('menuitemcheckbox').focus();
 await page.evaluate(()=>{window.readingItem=document.activeElement;window.readingChecked=readingItem.getAttribute('aria-checked');});
 for(const [language,revision]of [['zh-CN','6'],['en','7']]){
  await page.evaluate(({language,revision})=>postFrame({type:'localeChanged',locale:{preference:language,language,revision}}),{language,revision});await page.waitForFunction(language=>document.documentElement.lang===language,language);await menusFit();
  assert.deepEqual(await page.evaluate(()=>({same:document.activeElement===readingItem,checked:readingItem.getAttribute('aria-checked')===readingChecked,label:readingItem.firstChild.textContent,state:readingItem.querySelector('.shortcut').textContent,title:readingItem.title})),{same:true,checked:true,label:catalogs('terminal')[language]['reading.enterMarkers'],state:catalogs('terminal')[language]['state.off'],title:catalogs('terminal')[language]['reading.enterHelp']});
 }
 await page.keyboard.press('Escape');
 // A locale event cannot cancel or duplicate a pending native clipboard read.
 await page.evaluate(()=>{window.clipboardReads=0;sodeckClipboard.readText=valid=>{clipboardReads++;window.clipboardValid=valid;return new Promise(resolve=>window.finishClipboard=resolve);};});
 await page.locator('.xterm-helper-textarea').focus();await page.keyboard.press('Control+Shift+v');await page.waitForFunction(()=>Boolean(window.finishClipboard));
 await page.evaluate(()=>postFrame({type:'localeChanged',locale:{preference:'zh-CN',language:'zh-CN',revision:'8'}}));
 await page.waitForFunction(()=>document.documentElement.lang==='zh-CN');
 assert(await page.evaluate(()=>clipboardValid()));
 await page.evaluate(()=>finishClipboard('pending 中文 paste'));
 await page.waitForFunction(()=>requests.some(m=>m.params?.op==='write'));
 assert.equal(await page.evaluate(()=>new TextDecoder().decode(Uint8Array.from(requests.filter(m=>m.params?.op==='write').flatMap(m=>m.params.data)))),'pending 中文 paste');
 assert.equal(await page.evaluate(()=>clipboardReads),1);
 // Actual blur still cancels a late response.
 await page.evaluate(()=>{window.finishClipboard=undefined;requests.length=0;});
 await page.keyboard.press('Control+Shift+v');await page.waitForFunction(()=>Boolean(window.finishClipboard));
 await page.evaluate(()=>{dispatchEvent(new Event('blur'));finishClipboard('must-not-send');});
 await page.waitForTimeout(80);assert.equal(await page.evaluate(()=>requests.filter(m=>m.params?.op==='write').length),0);
 await page.evaluate(()=>postFrame({type:'unmount'}));
 assert.deepEqual(errors,[]);
 console.log('Plugin localization: file draft/cache/selection, retained keyboard menus/submenus/ARIA/clipboard target, network draft, real xterm identity/output/search/selection, and pending clipboard survival/cancellation passed.');
}finally{
 await browser.close();await new Promise(resolve=>server.close(resolve));
 const resolved=path.resolve(temporary);if(path.dirname(resolved)!==path.resolve(os.tmpdir())||!path.basename(resolved).startsWith('sodeck-plugin-localization-'))throw new Error('Unexpected temporary directory');
 fs.rmSync(resolved,{recursive:true,force:true});
}
