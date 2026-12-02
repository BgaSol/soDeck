import assert from 'node:assert/strict';
import fs from 'node:fs';
import {createServer} from 'vite';
import {chromium} from 'playwright';
const server=await createServer({server:{host:'127.0.0.1',port:0,strictPort:false}});await server.listen();
const browser=await chromium.launch({headless:true});const page=await browser.newPage({viewport:{width:900,height:650}}),errors=[];page.on('pageerror',e=>errors.push(String(e)));
const url=server.resolvedUrls.local[0];
fs.mkdirSync('artifacts/internationalization-ui',{recursive:true});
async function captureLanguageLayouts(state){
 for(const theme of ['light','dark','dopamine'])for(const width of [1100,720])for(const language of ['en','zh-CN']){
  await page.setViewportSize({width,height:720});
  await page.evaluate(({theme,language})=>{document.documentElement.dataset.theme=theme;accept({preference:language,language,revision:String(BigInt(locale().revision)+1n)});},{theme,language});
  const overflow=await page.evaluate(()=>{const selectors=['#layer-content','.settings-page','.connection-dialog'];return selectors.flatMap(selector=>[...document.querySelectorAll(selector)].filter(node=>node.getClientRects().length).map(node=>({selector,width:node.clientWidth,scroll:node.scrollWidth}))).filter(item=>item.scroll>item.width+1);});
  assert.deepEqual(overflow,[],`${state}/${theme}/${width}/${language}: no horizontal overflow`);
  if(state==='credentials')assert(await page.locator('.connection-dialog [data-prompt-accept]').isVisible(),'Credential action remains reachable');
  if(state==='dirty-settings')assert(await page.locator('#settings-save').isVisible(),'Draft save remains reachable');
  await page.screenshot({path:`artifacts/internationalization-ui/${state}-${theme}-${width}-${language}.png`});
 }
}
await page.route(url,route=>route.fulfill({contentType:'text/html; charset=utf-8',body:`<!doctype html><html><head><link rel="stylesheet" href="/style.css"></head><body><div id="app"></div><script type="module">
import {startLocalization,locale,acceptLocale,t,ht} from '/localization.ts';import {Shell} from '/shell.ts';import {ComponentSettings} from '/settings.ts';import {ConnectionsUi} from '/connections.ts';import {GeneralSettings} from '/general-settings.ts';import {settings as view} from '/settings-views.ts';import {updateDOM} from '/dom-update.ts';
let callback;window.calls=[];window.effective={preference:'system',language:'en',revision:'1'};window.pending=null;window.fail=false;
window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
window.__TAURI_INTERNALS__={transformCallback(fn){callback=fn;return 1;},invoke:async(command,args)=>{calls.push(command);if(command==='plugin:event|listen')return 1;if(command==='plugin:event|unlisten')return;if(command==='get_locale')return effective;if(command==='login_startup_state')return {enabled:false,state:'disabled',reason:null};if(command==='set_language'){await new Promise(resolve=>pending=resolve);if(fail){fail=false;throw Error('Disk unavailable');}effective={preference:args.language,language:args.language==='system'?'en':args.language,revision:String(BigInt(effective.revision)+1n)};callback({payload:effective});return effective;}if(command==='desktop_present')return {};if(command==='settings_catalog')return [{pluginId:'test.component',pageId:'display',title:'显示',version:'1',enabled:true,available:true,order:1}];if(command==='settings_page'){if(window.holdSettings)await new Promise(resolve=>window.releaseSettings=resolve);const declaration={title:'显示',groups:[{id:'group',title:'组',fields:[{key:'name',type:'string',title:'名称',description:'',default:'',apply:'live',options:[],presets:[],maxLength:128}]}]};return {pluginId:'test.component',pageId:'display',definitionToken:'stable-token',revision:'1',version:'1',values:{name:'用户文字'},savedValues:{name:'用户文字'},warnings:[],application:'pending',declaration:{...declaration,title:"Display",groups:declaration.groups.map(group=>({...group,title:"Group",fields:group.fields.map(field=>({...field,title:"Name"}))}))},sourceDeclaration:declaration,localizations:{'zh-CN':{},en:{'settings.display.title':'Display','settings.display.groups.group.title':'Group','settings.display.fields.name.title':'Name'}}};}throw Error(command);}};
window.stop=await startLocalization();window.locale=locale;window.accept=acceptLocale;window.emit=state=>callback({payload:state});
window.shell=new Shell(document.querySelector('#app'),true);window.initialNavigation=document.querySelector('[data-console-page="connections"]').textContent;
window.snapshot={os:'windows',preferences:{theme:'system',language:'system'},version:'test',target:'test',dataDirectory:'data',logDirectory:'logs'};
window.paint=()=>updateDOM(document.querySelector('#layer-content'),view(snapshot,'general',settings.state),false);
window.settings=new GeneralSettings(paint,async()=>paint());shell.navigate('settings');paint();settings.mount(true);window.t=t;window.ht=ht;window.initComponent=async()=>{const host=document.createElement('div');host.id='component-test';document.body.append(host);window.component=new ComponentSettings(()=>component.mount(host,true));await component.catalog();component.select('test.component/display');component.mount(host,true);};window.initConnection=()=>{window.connections=new ConnectionsUi('main',()=>{},()=>{});connections.apply([{attemptId:'a',serverId:'s',windowId:'main',state:'connecting',stage:'credentials',nodeIndex:0,nodeCount:1,endpoint:'user-host',context:null,error:null,sentBytes:'0',receivedBytes:'0',question:{kind:'credentials',id:'q',nodeIndex:0,name:'用户服务器',endpoint:'user-host',authentication:'password',username:'ops',privateKeyPath:null,message:null,remember:true}}]);};window.ready=true;
</script></body></html>`}));
try{
 await page.goto(url);await page.waitForFunction(()=>window.ready);
 assert.equal(await page.evaluate(()=>initialNavigation),'Connections','First Shell starts in the resolved language');
 assert.deepEqual(await page.evaluate(()=>calls.slice(0,2)),['plugin:event|listen','get_locale'],'Subscribe before first read');
 const select=page.locator('#language-preference');await select.selectOption('zh-CN');assert(await select.isDisabled());assert.equal(await page.evaluate(()=>locale().language),'en');
 await page.evaluate(()=>pending());await page.getByText('已保存，所有窗口将使用此语言。').waitFor();assert.equal(await page.locator('[data-console-page="connections"]').innerText(),'服务器连接');
 await page.evaluate(()=>fail=true);await select.selectOption('en');await page.evaluate(()=>pending());await page.locator('#language-feedback').filter({hasText:'Disk unavailable'}).waitFor();assert.equal(await select.inputValue(),'zh-CN');assert.equal(await page.evaluate(()=>locale().language),'zh-CN');
 await page.evaluate(()=>emit({preference:'en',language:'en',revision:'10'}));assert.equal(await page.locator('[data-console-page="connections"]').innerText(),'Connections');
 await page.evaluate(()=>accept({preference:'zh-CN',language:'zh-CN',revision:'3'}));assert.equal(await page.evaluate(()=>locale().language),'en');

 await page.evaluate(async()=>{settings.mount(false);window.holdSettings=true;await initComponent();const host=document.querySelector('#component-test');host.className='settings-page';document.querySelector('#layer-content').replaceChildren(host);});await page.waitForFunction(()=>!!window.releaseSettings);await page.evaluate(()=>{accept({preference:'zh-CN',language:'zh-CN',revision:'11'});releaseSettings();});await page.locator('#component-test [data-setting="name"]').waitFor();
 assert.equal(await page.locator('#component-test h2').textContent(),'显示','A delayed source response uses the language active when it is accepted');
 const input=page.locator('#component-test [data-setting="name"]');await input.fill('草稿 <>&');await input.focus();await input.evaluate(node=>{node.setSelectionRange(1,3);window.originalField=node;node.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true,data:'输入'}));});
 await page.evaluate(()=>accept({preference:'zh-CN',language:'zh-CN',revision:'12'}));
 assert.equal(await input.evaluate(node=>node===originalField),true);assert.equal(await input.inputValue(),'草稿 <>&');assert.equal(await input.evaluate(node=>document.activeElement===node),true);
 assert.equal(await input.evaluate(node=>node.selectionStart),1);assert.equal(await input.evaluate(node=>node.selectionEnd),3);
 await input.evaluate(node=>node.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true,data:'输入'})));
 await page.evaluate(()=>accept({preference:'en',language:'en',revision:'13'}));await page.getByRole('heading',{name:'Display',exact:true}).waitFor();
 assert.equal(await input.inputValue(),'草稿 <>&');assert.equal(await page.locator('#settings-save').isEnabled(),true,'Language refresh preserves dirty component draft');
 await page.evaluate(()=>initConnection());const prompt=page.locator('.connection-dialog');await prompt.waitFor();const secret=prompt.locator('[name="secret"]');await secret.fill('秘密 <>&');await secret.focus();await secret.evaluate(node=>{window.originalSecret=node;node.setSelectionRange(1,4);node.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true,data:'输入'}));});
 await page.evaluate(()=>accept({preference:'zh-CN',language:'zh-CN',revision:'14'}));
 assert.equal(await secret.evaluate(node=>node===originalSecret),true);assert.equal(await secret.inputValue(),'秘密 <>&');assert.equal(await secret.evaluate(node=>document.activeElement===node),true);assert.equal(await secret.evaluate(node=>node.selectionEnd),4);assert.equal(await prompt.getAttribute('aria-label'),'补充连接凭据');
 await secret.evaluate(node=>node.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true,data:'输入'})));await page.evaluate(()=>accept({preference:'en',language:'en',revision:'15'}));assert.equal(await prompt.getAttribute('aria-label'),'Waiting for credentials');assert.equal(await secret.inputValue(),'秘密 <>&');
 assert.equal(await page.evaluate(()=>ht('shell.connections.2',{count:1,value2:1})),'1 connection');assert.equal(await page.evaluate(()=>ht('shell.connections.2',{count:2,value2:2})),'2 connections');
 await captureLanguageLayouts('credentials');
 await page.evaluate(()=>connections.dispose());
 await captureLanguageLayouts('dirty-settings');
 assert.equal(await input.inputValue(),'草稿 <>&');assert.equal(await page.locator('#settings-save').isEnabled(),true);
 await page.evaluate(()=>{component.dispose();document.querySelector('#component-test')?.remove();settings.mount(true);paint();});
 await captureLanguageLayouts('general');
 const healthCodes=await page.evaluate(async()=>{
  const {health}=await import('/status.ts');const healthy={storageErrors:[],plugins:[]},failed={storageErrors:['raw error'],plugins:[]};
  return ['en','zh-CN'].map(language=>{accept({preference:language,language,revision:String(BigInt(locale().revision)+1n)});return [health(healthy),health(failed)];});
 });
 assert.deepEqual(healthCodes,[['healthy','attention'],['healthy','attention']],'Health decisions are independent of translated labels');
 await page.evaluate(async()=>{
  const {DomRegion,withLanguageUpdate}=await import('/dom-update.ts');
  const root=document.createElement('section');document.body.append(root);
  root.innerHTML='<input id="queued-language-input" value="draft"><button id="queued-language-button">中文</button>';
  window.queuedLanguageRegion=new DomRegion(root);
  root.querySelector('button').dispatchEvent(new PointerEvent('pointerdown',{bubbles:true,button:0,pointerId:61}));
  withLanguageUpdate(()=>queuedLanguageRegion.update(root,'<input id="queued-language-input" value="draft"><button id="queued-language-button">English</button>'));
  const field=root.querySelector('input');field.focus();field.value='draft continued';field.setSelectionRange(3,7);
  document.dispatchEvent(new PointerEvent('pointerup',{bubbles:true,pointerId:61}));
 });
 await page.waitForFunction(()=>document.querySelector('#queued-language-button').textContent==='English');
 assert.equal(await page.locator('#queued-language-input').inputValue(),'draft continued','Deferred language repaint preserves input received during a held pointer');
 assert.equal(await page.locator('#queued-language-input').evaluate(node=>node.selectionEnd),7);
 await page.evaluate(()=>{queuedLanguageRegion.dispose();document.querySelector('#queued-language-input').parentElement.remove();});
 await page.evaluate(async()=>{const {CloseCoordinator}=await import('/close.ts');window.closer=new CloseCoordinator(async()=>{throw Error('Unexpected close mutation');},()=> 'main',async()=>[],()=>{},()=>{});window.closeOp={id:'language-close',window:'main',target:{kind:'application',action:'exit'},phase:'deciding',revision:7,inputRound:1,decisionRevision:4,workspaces:[],views:[],inputs:{main:{}},dirty:[{id:'draft',title:'用户标题',dirty:true,busy:false}]};closer.receive(closeOp);window.originalClose=document.querySelector('dialog[open]');accept({preference:'en',language:'en',revision:String(BigInt(locale().revision)+1n)});});
 await page.getByRole('heading',{name:'Close application',exact:true}).waitFor();
 assert.equal(await page.locator('dialog[open] [data-decision="save"]').textContent(),'Save and close');
 assert.equal(await page.locator('dialog[open] [data-decision="cancel"]').textContent(),'Cancel');
 assert(await page.evaluate(()=>originalClose===document.querySelector('dialog[open]')));assert.equal(await page.evaluate(()=>closeOp.decisionRevision),4);assert.equal(await page.evaluate(()=>closeOp.phase),'deciding');
 await page.evaluate(()=>closer.dispose());
 assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
 await page.evaluate(()=>{settings.dispose();shell.dispose();stop();});assert.deepEqual(errors,[]);
 console.log('Production localization modules: initial language, listener ordering, pending/failure/readback, live Shell, stale revisions and disposal passed.');
}finally{await browser.close();await server.close();}
