import path from 'node:path';
// Real browser input and shipped file-menu code; no remote or native clipboard writes.
import assert from 'node:assert/strict';
import {before,after,test} from 'node:test';
import fs from 'node:fs';
import {packageMenuAssets} from './plugin-menu-assets.mjs';
import {createServer} from 'vite';
import {chromium} from 'playwright';
import {readCatalogs} from './plugin-localization-assets.mjs';
import {forwardCloseEvent} from './fixtures/events.js';

let server,browser,menuAsset;
before(async()=>{await packageMenuAssets('artifacts/menu-position/test-runtime');menuAsset=fs.readFileSync('artifacts/menu-position/test-runtime/ui/text-menu.js','utf8');server=await createServer({server:{port:0,strictPort:false}});await server.listen();browser=await chromium.launch({headless:true});});
after(async()=>{await browser?.close();await server?.close();});
const fixture=async()=>{
  const page=await browser.newPage({viewport:{width:400,height:540}});
  await page.route('**/__interactions__',route=>route.fulfill({contentType:'text/html',body:`<html><head><meta charset="utf-8"><style>@layer base,components,themes;</style><link rel="stylesheet" href="/@fs/${path.resolve('packages/ui/shared.css').replaceAll('\\','/')}"><link rel="stylesheet" href="/@fs/${path.resolve('packages/ui/themes.css').replaceAll('\\','/')}"></head><body><div id="chrome"></div><div id="tree-host"></div><script type="module">import {acceptLocale as fixtureLocale} from '/localization.ts';fixtureLocale({preference:'zh-CN',language:'zh-CN',revision:'1'});window.pluginT=SoDeckLocalization.createTranslator(${JSON.stringify(readCatalogs('plugins/files'))},()=>document.documentElement.lang);import {icon} from "/ui.ts";import {updateDOM,DomRegion} from "/dom-update.ts";const region=new DomRegion(document.querySelector("#chrome"));window.render={replace:updateDOM,patchChrome:(element,html)=>region.update(element,html),icon};</script></body></html>`}));
  await page.goto(server.resolvedUrls.local[0]+'__interactions__');await page.waitForFunction(()=>window.render);
  return page;
};

test('clipboard operations keep their original surface lifetime across real focus and lifecycle changes',async()=>{
  const page=await fixture(),errors=[];page.on('pageerror',error=>errors.push(String(error)));
  try{
    const sdk=fs.readFileSync('packages/localization/runtime.js','utf8')+'\n'+['index.js','clipboard.js'].map(file=>fs.readFileSync('packages/plugin-sdk/src/'+file,'utf8')).join('\n');
    await page.route('**/__clipboard__',route=>route.fulfill({contentType:'text/html',body:`<!doctype html><meta charset="utf-8"><textarea aria-label="输入"></textarea><script>${menuAsset}\n${sdk}</script><script>
      addEventListener('sodeck:mount',()=>window.ready=true);
      window.readClipboard=()=>{window.result=undefined;sodeckClipboard.readText().then(text=>window.result={text},error=>window.result={error:String(error)});};
      window.readRaw=()=>{window.result=undefined;sodeck.request('clipboard',{op:'read'}).then(data=>window.result={data},error=>window.result={error:String(error)});};
    </script>`}));
    await page.evaluate(async()=>{
      window.__TAURI_INTERNALS__={transformCallback:()=>1,invoke:async()=>1};
      const {Components}=await import('/components.ts');
      const host=document.querySelector('#chrome');host.innerHTML='<button id="outside">外部焦点</button>';
      window.component=new Components(host,async command=>{
        if(command==='clipboard_text')return new Promise(resolve=>window.finishRead=resolve);
        return {};
      },()=>{},async()=>{},async()=>true,{cancel:async()=>{}});
      window.surfaces=[];
      for(const token of ['one','two']){
        const frame=document.createElement('iframe');frame.title=token;frame.src='/__clipboard__';host.append(frame);
        await new Promise(resolve=>frame.onload=resolve);
        const surface={frame,token,visible:true,mounted:true,initialized:true,view:{id:token,context:{workspaceId:token,generation:1}}};
        component.shells.set(token,{surfaces:new Map([[token,surface]])});surfaces.push(surface);
        component.post(surface,{type:'mount',locale:{preference:'zh-CN',language:'zh-CN',revision:'1'}});
      }
    });
    const frames=page.frames().filter(frame=>frame.url().endsWith('/__clipboard__'));
    assert.equal(frames.length,2);
    for(const frame of frames)await frame.waitForFunction(()=>window.ready);
    const input=frames[0].getByRole('textbox');
    const beginRead=async()=>{await input.focus();await frames[0].evaluate(()=>window.readClipboard());await page.waitForFunction(()=>typeof window.finishRead==='function');};
    const finishRead=async()=>{await page.evaluate(()=>{finishRead('中文🙂');window.finishRead=undefined;});await frames[0].waitForFunction(()=>window.result);return frames[0].evaluate(()=>window.result);};
    await beginRead();
    await page.keyboard.press('ArrowLeft');
    await input.click();
    assert.deepEqual(await finishRead(),{text:'中文🙂'},'Input inside the same page is not a target change');
    for(const change of ['shell','surface','context','hidden','freeze','remount']){
      await beginRead();
      if(change==='shell'){await page.locator('#outside').click();await input.focus();}
      if(change==='surface'){await frames[1].getByRole('textbox').focus();await input.focus();}
      if(change==='context')await page.evaluate(()=>{surfaces[0].view.context.generation++;component.post(surfaces[0],{type:'contextChanged'});});
      if(change==='hidden')await page.evaluate(()=>{component.setSurfaceVisible(surfaces[0],false);component.setSurfaceVisible(surfaces[0],true);});
      if(change==='freeze')await page.evaluate(()=>{component.post(surfaces[0],{type:'flush',freeze:true});component.post(surfaces[0],{type:'transferCancelled'});});
      if(change==='remount')await page.evaluate(()=>{component.post(surfaces[0],{type:'unmount'});component.post(surfaces[0],{type:'mount',locale:{preference:'zh-CN',language:'zh-CN',revision:'1'}});});
      assert.deepEqual(await finishRead(),{text:null},change+' cancels without displaying a stale API error');
    }
    await beginRead();assert.deepEqual(await finishRead(),{text:'中文🙂'},'A fresh operation works after cancellation');
    await frames[0].evaluate(()=>window.readRaw());await page.waitForFunction(()=>typeof window.finishRead==='function');
    await page.locator('#outside').click();await input.focus();
    assert.match((await finishRead()).error,/失效/,'The host also cancels raw requests when another target is used');
    await frames[0].evaluate(()=>window.readRaw());await page.waitForFunction(()=>typeof window.finishRead==='function');
    await page.evaluate(()=>component.flush(['one'],true));
    assert.match((await finishRead()).error,/失效/,'A freezing host flush cancels native reads before their replies');
    await input.fill('before');await input.click({button:'right'});
    await frames[0].getByRole('menuitem',{name:/^粘贴/}).click();await page.waitForFunction(()=>typeof window.finishRead==='function');
    await page.evaluate(()=>{finishRead('after');window.finishRead=undefined;});
    await frames[0].waitForFunction(()=>document.querySelector('textarea').value.includes('after'));
    assert.deepEqual(errors,[]);
  }finally{await page.close();}
});

const stripFixture=async()=>{
  const page=await fixture();
  await page.evaluate(async()=>{
    await import('/style.css');const {TabStrip,tabControls}=await import('/tab-strip.ts');
    const host=document.querySelector('#chrome');host.innerHTML=`<header class="component-tabs sd-tab-strip" style="width:360px"><div class="tab-navigation"><div class="component-tab-list" role="tablist">${Array.from({length:20},(_,i)=>`<div class="component-tab sd-tab" data-tab-id="${i}"><button role="tab">服务器终端 ${i}</button><button class="sd-icon">×</button></div>`).join('')}</div>${tabControls('本组页面')}</div><button id="create">＋</button></header>`;
    window.strip=new TabStrip(host.querySelector('.component-tab-list'),host.querySelector('.tab-controls'));strip.update('0');
    window.positions=()=>({left:strip.viewport.scrollLeft,max:strip.viewport.scrollWidth-strip.viewport.clientWidth});
  });
  return page;
};

test('middle-click closes the captured tab once without selecting or taking text focus',async()=>{
  const page=await stripFixture();
  try {
    await page.evaluate(async()=>{
      const {TabCloseGesture}=await import('/tab-close-gesture.ts');
      window.closedTabs=[];window.gesture=new TabCloseGesture(strip.viewport,tab=>{
        const id=tab.dataset.tabId;return {valid:()=>tab.isConnected,close:async()=>closedTabs.push(id)};
      });
      const input=document.createElement('textarea');input.id='typing';document.body.append(input);input.focus();
      document.addEventListener('auxclick',event=>window.auxPrevented=event.defaultPrevented);
    });
    for(const selector of ['[role="tab"]','.sd-icon']){
      await page.locator('[data-tab-id="0"]').locator(selector).click({button:'middle'});
      assert.equal(await page.evaluate(()=>document.activeElement.id),'typing');
    }
    await page.locator('[data-tab-id="0"]').click({button:'middle',position:{x:2,y:2}});
    assert.deepEqual(await page.evaluate(()=>closedTabs),['0','0','0']);
    assert.equal(await page.evaluate(()=>auxPrevented),true);
    await page.locator('[data-tab-id="0"] [role="tab"]').click();
    await page.locator('[data-tab-id="0"] [role="tab"]').click({button:'right'});
    await page.locator('#create').click({button:'middle'});
    assert.equal(await page.evaluate(()=>closedTabs.length),3);
    await page.locator('#typing').focus();
    const tab=page.locator('[data-tab-id="0"]'),r=await tab.boundingBox();
    await page.mouse.move(r.x+10,r.y+10);await page.mouse.down({button:'middle'});
    await page.evaluate(()=>{document.querySelector('[data-tab-id="0"] [role="tab"]').textContent='Updated';gesture.validate();});
    await page.mouse.up({button:'middle'});
    assert.equal(await page.evaluate(()=>closedTabs.length),4,'A title update retains the original tab');
  } finally {await page.close();}
});

async function closeFixture(){
  const page=await fixture();
  await page.route('**/__fixture_events.js',route=>route.fulfill({contentType:'text/javascript',body:fs.readFileSync('scripts/fixtures/events.js')}));
  await page.evaluate(async()=>{
    const {installFixtureEvents}=await import('/__fixture_events.js');
    window.__TAURI_INTERNALS__={};installFixtureEvents();
    window.CloseCoordinator=(await import('/close.ts')).CloseCoordinator;
  });
  return page;
}

test('close requests stay idle and share a result even when the terminal event precedes prepare',async()=>{
  const page=await closeFixture();
  try {
    await page.clock.install();
    await page.evaluate(async()=>{
      window.counts={lists:0,status:0};
      window.op={id:'early',window:'main',target:{kind:'views',ids:['a']},phase:'cleaning',revision:4,inputRound:2,decisionRevision:1,workspaces:[],views:['a'],inputs:{main:{}},dirty:[]};
      window.acks=[];
      window.closer=new CloseCoordinator(async (command,args)=>{
        if(command==='close_ack'){acks.push(args);return;}
        if(command==='close_register_host')return;
        if(command==='close_operations'){counts.lists++;return [];}
        if(command==='close_status'){counts.status++;return op;}
        if(command==='close_prepare'){
          if(op.id==='early')emitTestEvent('core-close-changed',{...op,phase:'completed',revision:5});
          return op;
        }
        throw new Error('Unexpected command '+command);
      },()=> 'main',async()=>[],()=>{},()=>{});
      await closer.start();
    });
    await page.clock.fastForward(300000);
    assert.deepEqual(await page.evaluate(()=>counts),{lists:1,status:0});
    assert.equal(await page.evaluate(()=>closer.request(op.target)),true);
    await page.evaluate(()=>{
      window.op={...op,id:'shared'};
      window.results=[];
      for(let i=0;i<2;i++)void closer.request(op.target).then(done=>results.push(done));
    });
    await page.clock.runFor(3200);
    assert.deepEqual(await page.evaluate(()=>({counts,results})),{counts:{lists:1,status:0},results:[]});
    await page.evaluate(()=>{
      emitTestEvent('core-close-changed',{...op,phase:'aborted',revision:3});
    });
    const completed=await page.evaluate(()=>({...op,phase:'completed',revision:5}));
    for(let attempt=0;attempt<2;attempt++)
      forwardCloseEvent({event:'core-close-redelivery',payload:{windows:['main'],operation:completed}},[page]);
    await page.waitForFunction(()=>acks.length===3);
    assert.deepEqual(await page.evaluate(()=>results),[true,true]);
    assert.deepEqual(await page.evaluate(()=>acks.map(a=>[a.operationId,a.revision])),[['early',5],['shared',5],['shared',5]]);
    await page.evaluate(()=>{window.op={...op,id:'dispose'};window.waiting=closer.request(op.target);});
    await page.evaluate(()=>closer.dispose());
    assert.equal(await page.evaluate(()=>waiting),false);
    await page.clock.runFor(1200);
    assert.deepEqual(await page.evaluate(()=>counts),{lists:1,status:0});
  } finally {await page.close();}
});

test('cleanup failures keep external details literal and localize only live controls',async()=>{
  const page=await closeFixture();
  try {
    const detail='Page <b>1</b> · Could not release the page · <img src=x> & 远端';
    await page.evaluate(async error=>{
      const {acceptLocale}=await import('/localization.ts');
      window.switchCloseLanguage=acceptLocale;
      acceptLocale({preference:'en',language:'en',revision:'17'});
      const op={id:'failed',window:'main',target:{kind:'views',ids:['a']},phase:'failed',failedStage:'cleaning',error,revision:3,inputRound:2,decisionRevision:1,workspaces:[],views:['a'],inputs:{main:{}},dirty:[]};
      window.closer=new CloseCoordinator(async command=>{
        if(command==='close_operations')return [op];
        if(command==='close_status')return op;
      },()=> 'main',async()=>[],()=>{},()=>{});
      await closer.start();
    },detail);
    const dialog=page.locator('dialog[open]');
    await dialog.getByRole('button',{name:'Continue closing'}).waitFor();
    assert.equal(await dialog.locator('[data-decision=cancel], [data-decision=discard], img, b').count(),0);
    await page.evaluate(()=>switchCloseLanguage({preference:'zh-CN',language:'zh-CN',revision:'18'}));
    await dialog.getByRole('button',{name:'继续完成关闭'}).waitFor();
    assert.equal(await dialog.getByRole('alert').textContent(),detail);
    await page.evaluate(()=>closer.dispose());
  } finally {await page.close();}
});

test('native close events cross the fixture bridge and reuse one input report per round',async()=>{
  const page=await closeFixture();
  try {
    const op={id:'native',window:'main',target:{kind:'application',action:'exit'},phase:'preparing',revision:1,inputRound:1,decisionRevision:1,workspaces:[],views:[],inputs:{main:null},dirty:[]};
    await page.evaluate(async op=>{
      window.flushes=0;window.collects=0;window.submitted=[];
      window.closer=new CloseCoordinator(async(command,args)=>{
        if(command==='close_register_host')return;
        if(command==='close_ack')return;
        if(command==='close_operations')return [];
        if(command==='close_status')return op;
        if(command==='close_report_inputs'){
          submitted.push(args.report);
          if(submitted.length===1)throw new Error('Lost first submission');
          return {...op,revision:2,inputs:{main:args.report}};
        }
        throw new Error('Unexpected command '+command);
      },()=> 'main',async()=>{flushes++;return ['surface'];},(_,blocked)=>window.blocked=blocked,()=>{});
      closer.hostInputs=async()=>{collects++;return [];};
      await closer.start();
    },op);
    assert.equal(forwardCloseEvent({value:'command response'},[page]),false);
    assert.equal(forwardCloseEvent({event:'core-close-changed',payload:op},[page]),true);
    await page.waitForFunction(()=>submitted.length===2,undefined,{timeout:3000});
    forwardCloseEvent({event:'core-close-changed',payload:op},[page]);
    forwardCloseEvent({event:'core-close-changed',payload:{...op,revision:3,phase:'aborted'}},[page]);
    await page.waitForFunction(()=>blocked===false);
    const result=await page.evaluate(()=>({flushes,collects,submitted}));
    assert.equal(result.flushes,1);
    assert.equal(result.collects,1);
    assert.equal(result.submitted.length,2);
    assert.deepEqual(result.submitted[0],result.submitted[1]);
    await page.evaluate(()=>closer.dispose());
  } finally {await page.close();}
});

test('close recovery confirms newly discovered active and terminal revisions',async()=>{
  const page=await closeFixture();
  try {
    await page.evaluate(async()=>{
      window.acks=[];
      const op={id:'recovered',window:'main',target:{kind:'views',ids:['a']},phase:'cleaning',revision:4,inputRound:2,decisionRevision:1,workspaces:[],views:['a'],inputs:{main:{}},dirty:[]};
      let reads=0;
      window.closer=new CloseCoordinator(async(command,args)=>{
        if(command==='close_register_host')return;
        if(command==='close_ack'){acks.push(args.revision);return;}
        if(command==='close_operations')return ++reads<3?[op]:[];
        if(command==='close_status')return {...op,phase:'completed',revision:5};
        throw new Error('Unexpected command '+command);
      },()=> 'main',async()=>[],(_,blocked)=>window.blocked=blocked,()=>{});
      await closer.start();
      await closer.recover();
      await closer.recover();
      closer.dispose();
    });
    assert.deepEqual(await page.evaluate(()=>({acks,blocked})),{acks:[4,5],blocked:false});
  } finally {await page.close();}
});

test('expired close receipts release blocked views and expose the next pending dialog',async()=>{
  const page=await closeFixture();
  try {
    await page.evaluate(async()=>{
      window.pendingClose={id:'first',window:'main',target:{kind:'views',ids:['a']},phase:'deciding',revision:2,inputRound:1,decisionRevision:1,workspaces:[],views:['a'],inputs:{main:{}},dirty:[{title:'First draft'}]};
      window.second={...pendingClose,id:'second',views:['b'],dirty:[{title:'Second draft'}]};
      window.closer=new CloseCoordinator(async(command,args)=>{
        if(command==='close_register_host'||command==='close_ack')return;
        if(command==='close_operations')return window.recovering?[second]:[];
        if(command==='close_prepare')return pendingClose;
        if(command==='close_status'&&args.operationId==='first')throw {data:{code:'closeOperationExpired'}};
        throw new Error('Unexpected command '+command);
      },()=> 'main',async()=>[],ids=>window.blockedViews=ids,()=>{});
      await closer.start();
      window.receipt=closer.request(pendingClose.target);
    });
    await page.getByText('First draft').waitFor();
    await page.evaluate(()=>{
      emitTestEvent('core-close-changed',second);
      window.recovering=true;
      window.dispatchEvent(new Event('focus'));
    });
    assert.equal(await page.evaluate(()=>receipt),false);
    assert.deepEqual(await page.evaluate(()=>blockedViews),['b']);
    assert.match(await page.locator('.component-close-dialog').innerText(),/Second draft/);
    await page.evaluate(()=>{
      closer.receive(pendingClose);
      closer.receive({...pendingClose,id:'second',revision:3,phase:'aborted'});
    });
    assert.deepEqual(await page.evaluate(()=>blockedViews),[]);
    assert.equal(await page.locator('.component-close-dialog').count(),0);
    await page.evaluate(()=>closer.dispose());
  } finally {await page.close();}
});

test('a failed automatic tab close exposes recovery without replaying the decision',async()=>{
  const page=await fixture();
  try {
    await page.evaluate(async()=>{
      const {CloseCoordinator}=await import('/close.ts');window.decisions=0;
      window.closer=new CloseCoordinator(async command=>{if(command==='close_decide'){decisions++;throw new Error('Decision response unavailable');}},()=> 'main',async()=>[],()=>{},()=>{});
      window.operation={id:'close-one',window:'main',target:{kind:'views',ids:['one']},phase:'deciding',revision:1,inputRound:1,decisionRevision:1,workspaces:['w'],views:['one'],inputs:{},dirty:[]};
      closer.receive(operation);
    });
    await page.locator('.component-close-dialog').waitFor();
    await page.evaluate(()=>{closer.receive(operation);closer.receive(operation);});
    assert.equal(await page.evaluate(()=>decisions),1,'Unknown results require an explicit next decision');
    await page.locator('[data-decision="discard"]').click();
    assert.equal(await page.evaluate(()=>decisions),2,'The user can explicitly retry');
    await page.evaluate(()=>closer.dispose());
    assert.equal(await page.locator('.component-close-dialog').count(),0);
  } finally {await page.close();}
});

test('middle-click cancels on drag, invalidation, replacement, blur, scrolling and disposal',async()=>{
  const page=await stripFixture();
  try {
    await page.evaluate(async()=>{
      const {TabCloseGesture}=await import('/tab-close-gesture.ts');
      window.closedTabs=[];window.valid=true;window.gesture=new TabCloseGesture(strip.viewport,tab=>({valid:()=>valid&&tab.isConnected,close:async()=>closedTabs.push(tab.dataset.tabId)}));
    });
    for(const reason of ['drag','outside','invalid','replacement','blur','scroll','escape','mixed','dispose']){
      await page.evaluate(()=>{strip.reveal('0',false);window.valid=true;});
      const r=await page.locator('[data-tab-id="0"]').boundingBox();
      await page.mouse.move(r.x+10,r.y+10);await page.mouse.down({button:'middle'});
      if(reason==='drag')await page.mouse.move(r.x+20,r.y+10);
      else if(reason==='outside')await page.mouse.move(r.x+10,r.y+50);
      else if(reason==='escape')await page.keyboard.press('Escape');
      else if(reason==='mixed'){await page.mouse.down({button:'left'});await page.mouse.up({button:'left'});}
      else await page.evaluate(reason=>{
        if(reason==='invalid'){valid=false;gesture.validate();valid=true;}
        if(reason==='replacement'){const tab=document.querySelector('[data-tab-id="0"]');tab.replaceWith(tab.cloneNode(true));gesture.validate();}
        if(reason==='blur')window.dispatchEvent(new Event('blur'));
        if(reason==='scroll')strip.viewport.dispatchEvent(new Event('scroll'));
        if(reason==='dispose')gesture.dispose();
      },reason);
      await page.mouse.up({button:'middle'});
      assert.deepEqual(await page.evaluate(()=>closedTabs),[],reason+' cannot close a replacement tab');
    }
    await page.locator('[data-tab-id="0"]').click({button:'middle'});
    assert.deepEqual(await page.evaluate(()=>closedTabs),[],'Disposed listeners never revive');
  } finally {await page.close();}
});

test('cross-volume navigation keeps the old tree when preparing a new directory fails',async()=>{
  const page=await fixture();
  try{
    await page.addScriptTag({path:'plugins/files/ui/tree.js'});
    const result=await page.evaluate(async()=>{
      const nodes=new Map([['/C:/keep',{path:'/C:/keep',cursor:'old-cursor'}]]),closed=[];
      const tree=Object.create(FileTree.prototype);Object.assign(tree,{nodes,expanded:new Set(['/C:']),rootPath:'/C:',selected:'/C:/keep',navigationEpoch:0,contextEpoch:0,disposed:false,data:async(action,p)=>{
        if(action==='closeDirectory'){closed.push(p.cursor);return {};}
        if(action==='stat')return {path:p.path,attrs:{kind:'directory'}};
        if(p.path==='/D:')return {entries:[],cursor:'prepared-cursor',more:false};
        throw new Error('directory access denied');
      }});
      let error;try{await tree.locateResolved({path:'/D:/blocked',attrs:{kind:'directory'}});}catch(e){error=e.message;}
      return {error,root:tree.rootPath,selected:tree.selected,sameNodes:tree.nodes===nodes,closed};
    });
    assert.deepEqual(result,{error:'directory access denied',root:'/C:',selected:'/C:/keep',sameNodes:true,closed:['prepared-cursor']});
  }finally{await page.close();}
});

test('motion times accept seconds and milliseconds with the same limits and reduced-motion policy',async()=>{
  const page=await fixture();
  try{
    const values=await page.evaluate(async()=>{
      const {motionDuration}=await import('/motion.js'),node=document.querySelector('#chrome');
      const cases=['160ms','.16s','1.6e-1s','160','0ms','0s','-0.1s','1s','bad'];
      return cases.map(value=>{node.style.setProperty('--sd-motion-enter',value);return motionDuration(node);});
    });
    assert.deepEqual(values,[160,160,160,160,0,0,0,300,160]);
    await page.emulateMedia({reducedMotion:'reduce'});
    assert.equal(await page.evaluate(async()=>{const {motionDuration}=await import('/motion.js');document.querySelector('#chrome').style.setProperty('--sd-motion-enter','.16s');return motionDuration(document.querySelector('#chrome'));}),0);
  }finally{await page.close();}
});

test('independently bundled plugin motion keeps second-based CSS times in milliseconds',async()=>{
  const page=await fixture();
  try{
    await page.addScriptTag({content:menuAsset});
    const timings=await page.evaluate(()=>{
      const node=document.querySelector('#chrome');node.innerHTML='<button>操作</button>';
      return ['enter','exit','feedback','layout'].map((kind,i)=>{
        node.style.setProperty('--sd-motion-'+kind,['.16s','.1s','.1s','.2s'][i]);
        return SoDeckMotion.animateMotion(node,[{opacity:0},{opacity:1}],kind).effect.getTiming().duration;
      });
    });
    assert.deepEqual(timings,[160,100,100,200]);
  }finally{await page.close();}
});

test('motion preserves entity and input identity, exits without live controls and stops on reduced motion',async()=>{
  const page=await fixture();
  try {
    await page.evaluate(()=>{
      const host=document.querySelector('#chrome');host.style.display='flex';
      window.motionMarkup=(ids,text='等待')=>'<input id="motion-input" value="草稿">'+ids.map(id=>'<div data-dom-key="motion:'+id+'" data-motion="item" style="width:60px"><button data-action="select" data-id="'+id+'">'+id+'</button></div>').join('')+'<span id="motion-status" data-motion="feedback">'+text+'</span>';
      render.replace(host,motionMarkup([1,2,3]));
      window.motionInput=document.querySelector('#motion-input');motionInput.focus();motionInput.setSelectionRange(1,2);
      window.retainedMotionNode=host.querySelector('[data-dom-key="motion:2"]');
    });
    await page.evaluate(()=>Promise.all(document.getAnimations().map(animation=>animation.finished.catch(()=>{}))));
    const changedFeedback=await page.evaluate(()=>{render.replace(document.querySelector('#chrome'),motionMarkup([2,3],'完成'));return document.querySelector('#motion-status').getAnimations().some(a=>a.id==='sd-motion:feedback');});
    assert.equal(await page.locator('[data-dom-key="motion:1"]').count(),0,'Exit effects must not retain a live entity or action target');
    assert.equal(await page.locator('[data-id="1"]').count(),0);
    assert.equal(await page.evaluate(()=>retainedMotionNode===document.querySelector('[data-dom-key="motion:2"]')),true);
    assert.deepEqual(await page.evaluate(()=>({focused:document.activeElement===motionInput,start:motionInput.selectionStart,end:motionInput.selectionEnd})),{focused:true,start:1,end:2});
    assert.equal(changedFeedback,false,'Text updates must not flash during continuous search or polling');
    await page.evaluate(()=>Promise.all(document.getAnimations().map(animation=>animation.finished.catch(()=>{}))));
    await page.evaluate(()=>render.replace(document.querySelector('#chrome'),motionMarkup([2,3],'完成')));
    assert.equal(await page.locator('#chrome').evaluate(el=>el.getAnimations({subtree:true}).length),0,'Identical background refresh must not restart motion');
    const {before,after}=await page.evaluate(async()=>{
      const {enterMotion}=await import('/motion.js'),node=document.querySelector('#motion-status');
      const animation=enterMotion(node);animation.pause();animation.currentTime=35;
      const before=Number(getComputedStyle(node).opacity);enterMotion(node);
      return {before,after:Number(getComputedStyle(node).opacity)};
    });
    assert(Math.abs(before-after)<.15,'Interrupted entrance must start from its current presentation');
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.waitForTimeout(30);
    assert.equal(await page.locator('#chrome').evaluate(el=>el.getAnimations({subtree:true}).length),0);
    await page.evaluate(()=>render.replace(document.querySelector('#chrome'),motionMarkup([2,3,4],'完成')));
    assert.equal(await page.locator('[data-dom-key="motion:4"]').evaluate(el=>el.getAnimations().length),0);
    assert.equal(await page.locator('#motion-status').innerText(),'完成');
  } finally { await page.close(); }
});

test('interrupted exits preserve presentation and hidden mounts reject late motion',async()=>{
  const page=await fixture();
  try {
    const result=await page.evaluate(async()=>{
      const motion=await import('/motion.js'),host=document.querySelector('#chrome');
      host.innerHTML='<div class="sd-menu" style="width:180px"><button>复制地址</button></div>';
      const node=host.firstChild,animation=motion.enterMotion(node);animation.pause();animation.currentTime=12;
      const before=Number(getComputedStyle(node).opacity),border=getComputedStyle(node).borderTopColor;
      motion.exitMotion(node);node.hidden=true;
      const ghost=document.querySelector('[inert][aria-hidden="true"]');
      const exit={before,after:Number(getComputedStyle(ghost).opacity),border,exitBorder:getComputedStyle(ghost).borderTopColor};
      dispatchEvent(new CustomEvent('sodeck:visibilityChanged',{detail:{visible:false}}));
      node.hidden=false;motion.enterMotion(node);
      const hidden=node.getAnimations().filter(a=>a.id.startsWith('sd-motion:')).length;
      const projections=document.querySelectorAll('[inert][aria-hidden="true"]').length;
      dispatchEvent(new CustomEvent('sodeck:mount',{detail:{visible:true}}));
      motion.enterMotion(node);
      const remounted=node.getAnimations().filter(a=>a.id.startsWith('sd-motion:')).length;
      dispatchEvent(new Event('sodeck:unmount'));motion.enterMotion(node);
      return {exit,hidden,projections,remounted,unmounted:node.getAnimations().length};
    });
    assert(Math.abs(result.exit.before-result.exit.after)<.05,'Closing starts at the presented opacity');
    assert.equal(result.exit.border,result.exit.exitBorder);
    assert.equal(result.hidden,0);assert.equal(result.projections,0);assert.equal(result.remounted,1);assert.equal(result.unmounted,0);
  } finally {await page.close();}
});

test('motion measurement is bounded and reduced motion performs no geometry reads',async()=>{
  const page=await fixture();
  try {
    await page.evaluate(()=>{
      const host=document.querySelector('#chrome');host.innerHTML='<div data-motion="item">item</div>'.repeat(1000);window.geometryReads=0;
      for(const node of host.children)node.getBoundingClientRect=()=>{geometryReads++;return new DOMRect(0,0,30,20);};
    });
    const measured=await page.evaluate(async()=>{const {captureMotion}=await import('/motion.js');return {count:captureMotion(document.querySelector('#chrome')).size,reads:geometryReads};});
    assert.deepEqual(measured,{count:40,reads:40});
    await page.emulateMedia({reducedMotion:'reduce'});
    assert.deepEqual(await page.evaluate(async()=>{geometryReads=0;const {captureMotion}=await import('/motion.js');return {count:captureMotion(document.querySelector('#chrome')).size,reads:geometryReads};}),{count:0,reads:0});
  } finally {await page.close();}
});

test('exit snapshots preserve scaled geometry and scrolled content and can be cancelled synchronously',async()=>{
  const page=await fixture();
  try{
    const result=await page.evaluate(async()=>{
      const motion=await import('/motion.js'),node=document.createElement('div');
      node.className='sd-menu';node.style.cssText='position:fixed;left:70px;top:80px;width:220px;height:140px;transform-origin:180px 0';
      node.innerHTML='<div class="sd-menu-list">'+Array.from({length:15},(_,i)=>`<button data-action="row" id="row-${i}">操作 ${i}</button>`).join('')+'</div>';document.body.append(node);
      node.firstChild.scrollTop=160;
      const animation=motion.animateMotion(node,[{opacity:.7,transform:'translateY(-3px) scale(.985)'},{opacity:1,transform:'none'}]);animation.pause();animation.currentTime=0;
      const measure=el=>{const r=el.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height};};
      const before={root:measure(node),row:measure(node.firstChild.firstChild),scroll:node.firstChild.scrollTop};
      const exit=motion.exitMotion(node);node.remove();
      const ghost=document.querySelector('[inert][aria-hidden="true"]');
      const after={root:measure(ghost),row:measure(ghost.firstChild.firstChild),scroll:ghost.firstChild.scrollTop};
      const safe=!ghost.querySelector('[data-action],[id],[role],[tabindex]');
      exit?.cancel();exit?.cancel();
      return {before,after,safe,remaining:document.querySelectorAll('[inert][aria-hidden="true"]').length};
    });
    assert.equal(result.after.scroll,result.before.scroll,'The closing menu must show the same scrolled rows');
    for(const part of ['root','row'])for(const key of ['x','y','width','height'])assert(Math.abs(result.before[part][key]-result.after[part][key])<.1,`${part}.${key} must not jump at exit`);
    assert(result.safe);assert.equal(result.remaining,0,'Cancellation removes the visual projection synchronously');
  }finally{await page.close();}
});

test('reversing layout motion starts at the displayed row position',async()=>{
  const page=await fixture();
  try{
    const result=await page.evaluate(async()=>{
      const {captureMotion,settleMotion}=await import('/motion.js'),root=document.querySelector('#chrome');
      root.innerHTML='<div id="spacer" style="height:200px"></div><div data-motion="item" style="height:20px">row</div>';
      const spacer=root.firstElementChild,row=root.lastElementChild;
      let before=captureMotion(root);spacer.style.height='300px';settleMotion(root,before);
      const animation=row.getAnimations()[0];animation.pause();animation.currentTime=30;
      const presented=row.getBoundingClientRect().top;before=captureMotion(root);spacer.style.height='200px';settleMotion(root,before);
      const next=row.getBoundingClientRect().top;
      return {presented,next};
    });
    assert(Math.abs(result.presented-result.next)<1,'Reversal must measure the untransformed destination and retain the current presentation');
  }finally{await page.close();}
});
test('file progress reflects observed bytes and only interpolates the same current file',async()=>{
  const page=await fixture();
  try {
    await page.addScriptTag({content:fs.readFileSync('plugins/files/ui/transfer.js','utf8')});
    await page.evaluate(()=>{
      window.tasks=[{id:'batch',state:'running',kind:'upload',current:'/a',currentOperation:{id:'copy',received:'25',total:'100',transfer:{phase:'transferring',commitState:'pending'}},completedBytes:'0',transferredBytes:'25',completed:0,failed:0,skipped:0}];
      let revision=0;
      window.transfers=new FileTransfers({mount:{capabilities:{viewRead:true,viewChanged:true}},host:document.querySelector('#chrome'),request:async()=>({revision:String(++revision),changeRevision:String(revision),tasks:structuredClone(tasks)}),message:text=>{throw new Error(text);}});
      transfers.panel.open=true;
      window.paintTasks=async()=>{await (transfers.ready?transfers.readCurrent():transfers.activate());};
    });
    await page.evaluate(()=>paintTasks());
    const meter=page.getByRole('progressbar');
    assert.equal(await meter.getAttribute('aria-valuenow'),'25');
    assert.equal(await meter.getAttribute('aria-valuemax'),'100');
    await page.waitForTimeout(220);
    const frames=await page.evaluate(async()=>{
      tasks[0].currentOperation.received='75';await paintTasks();
      return document.querySelector('.transfer-progress span').getAnimations()[0].effect.getKeyframes().map(frame=>frame.transform);
    });
    assert.deepEqual(frames,['scaleX(0.25)','scaleX(0.75)']);
    assert.equal(await meter.getAttribute('aria-valuenow'),'75','Accessible value uses the observed bytes immediately');
    await page.evaluate(async()=>{tasks[0].current='/b';tasks[0].currentOperation.id='next-copy';tasks[0].currentOperation.received='10';await paintTasks();});
    assert.equal(await meter.locator('span').evaluate(el=>el.getAnimations().length),0,'A new file must not inherit prior file progress');
    await page.evaluate(()=>paintTasks());
    assert.equal(await meter.locator('span').evaluate(el=>el.getAnimations().length),0,'Repeated observations do not restart progress');
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.evaluate(async()=>{tasks[0].currentOperation.received='200';await paintTasks();});
    assert.equal(await meter.getAttribute('aria-valuenow'),'100');
    assert.equal(await meter.locator('span').evaluate(el=>el.getAnimations().length),0);
    for(const change of [{currentOperation:{id:'copy',received:'200',total:'0',transfer:{phase:'transferring'}}},{state:'needsReview'},{state:'completed'}]){
      await page.evaluate(async change=>{Object.assign(tasks[0],change);await paintTasks();},change);
      assert.equal(await meter.count(),0,'Unknown totals and terminal results have no simulated progress');
    }
    await page.evaluate(()=>transfers.dispose());
  } finally { await page.close(); }
});

test('file task rows and meters survive updates and one completion batch has one notice',async()=>{
  const page=await fixture();
  try {
    await page.addScriptTag({content:fs.readFileSync('plugins/files/ui/transfer.js','utf8')});
    await page.evaluate(async()=>{
      window.tasks=[1,2].map(id=>({id:String(id),state:'running',kind:'upload',current:'/a',currentOperation:{id:'copy',received:'25',total:'100',transfer:{phase:'transferring',commitState:'pending'}},completedBytes:'0',transferredBytes:'25',completed:0,failed:0,skipped:0}));
      let revision=0;
      window.messages=[];window.transfers=new FileTransfers({mount:{capabilities:{viewRead:true,viewChanged:true}},host:document.querySelector('#chrome'),request:async()=>({revision:String(++revision),changeRevision:String(revision),tasks:structuredClone(tasks)}),message:text=>messages.push(text)});
      transfers.panel.open=true;await transfers.activate();
      window.row=document.querySelector('[data-batch="1"]');window.fill=row.querySelector('.transfer-progress span');
      row.querySelector('button').focus();
      tasks[0].currentOperation.received='75';await transfers.readCurrent();
    });
    assert(await page.evaluate(()=>row===document.querySelector('[data-batch="1"]')&&fill===row.querySelector('.transfer-progress span')));
    assert.equal(await page.evaluate(()=>document.activeElement.dataset.control),'1/取消任务','A task update keeps focus on the same logical task control');
    await page.evaluate(async()=>{for(const task of tasks)task.state='completed';await transfers.readCurrent();});
    assert(await page.evaluate(()=>row===document.querySelector('[data-batch="1"]')&&transfers.groups.completed.list.contains(row)));
    assert.deepEqual(await page.evaluate(()=>messages),['2 项文件任务已结束']);
  } finally {await page.close();}
});

test('file tree refresh retains row identity, scroll and an open pointer menu',async()=>{
  const page=await fixture();
  try{
    await page.addStyleTag({content:fs.readFileSync('plugins/files/ui/style.css','utf8')});
    await page.addScriptTag({content:fs.readFileSync('plugins/files/ui/tree.js','utf8')});
    await page.evaluate(async()=>{
      await import('/menu-position.js');document.querySelector('#tree-host').style.height='350px';
      window.tree=new FileTree(document.querySelector('#tree-host'),{data:async()=>({}),event:async()=>({}),request:async()=>({}),message:()=>{}});
      tree.restoring=true;const root=tree.node('/');root.loaded=true;root.children=Array.from({length:100},(_,i)=>'/item-'+i);for(const path of root.children)tree.node(path,{kind:'file',size:1024});tree.expanded.add('/');tree.render();tree.tree.scrollTop=800;
      window.retainedRow=tree.row('/item-35');const rect=retainedRow.getBoundingClientRect();tree.showMenu(tree.nodes.get('/item-35'),rect.left+20,rect.top+5);
    });
    await page.getByRole('menuitem',{name:'复制路径',exact:true}).waitFor({state:'visible'});
    const stable=await page.evaluate(()=>{window.retainedMenu=tree.menu;window.scrollBefore=tree.tree.scrollTop;const name=retainedRow.querySelector('.tree-name');const changes=[];const observer=new MutationObserver(items=>changes.push(...items));observer.observe(tree.tree,{childList:true,subtree:true});tree.render();changes.push(...observer.takeRecords());observer.disconnect();return {sameName:name===retainedRow.querySelector('.tree-name'),removed:changes.flatMap(c=>[...c.removedNodes]).filter(n=>n===retainedRow||n.contains?.(retainedRow)).length};});
    assert.deepEqual(stable,{sameName:true,removed:0},'Unchanged file rows and their contents remain attached');
    assert.equal(await page.evaluate(()=>tree.tree.scrollTop),await page.evaluate(()=>scrollBefore),'Reusing rows must capture scroll before moving any existing node');
    await page.waitForTimeout(200);
    assert(await page.evaluate(()=>retainedRow===tree.row('/item-35')&&retainedMenu===tree.menu&&retainedMenu.isConnected));
    const changes=await page.evaluate(async()=>{
      const calls=[], messages=[],root=tree.nodes.get('/');
      root.pages=2;
      const closed=tree.node('/closed');closed.loaded=true;
      let fail=true;
      tree.message=text=>messages.push(text);
      tree.data=async(action,{path,next,cursor})=>{
        if(action==='closeDirectory'){calls.push('close '+cursor);return;}
        calls.push(path+(next?' page2':' page1'));
        if(next&&fail)throw new Error('remote read failed');
        return {entries:Array.from({length:50},(_,i)=>({name:'item-'+(next?50+i:i),attrs:{kind:'file',size:1024}})),more:!next,cursor:next?null:'next'};
      };
      await tree.refreshChanged(new Set(['/other','/closed']),()=>true);
      let failure;
      try{await tree.refreshChanged(new Set(['/']),()=>true);}catch(e){failure=e.message;}
      const preserved=root.children.length;
      fail=false;
      await tree.refreshChanged(new Set(['/']),()=>true);
      return {calls,messages,failure,preserved,closedLoaded:closed.loaded,pages:root.pages,
        stable:retainedRow===tree.row('/item-35')&&retainedMenu===tree.menu&&tree.tree.scrollTop===scrollBefore};
    });
    assert.deepEqual(changes,{calls:['/ page1','/ page2','close next','/ page1','/ page2'],messages:[],failure:'remote read failed',
      preserved:100,closedLoaded:false,pages:2,stable:true},'Task invalidation touches only loaded directories, retaining pages and their reading position');
  }finally{await page.close();}
});

test('recursive deletion refreshes parents before children and retires only detached branches',async()=>{
  const page=await fixture();
  try {
    await page.addScriptTag({content:fs.readFileSync('plugins/files/ui/tree.js','utf8')});
    const results=await page.evaluate(async()=>{
      const results=[];
      for(const paths of [['/ui-target/nested','/ui-target','/'],['/','/ui-target','/ui-target/nested'],null]){
        const reads=[],closed=[];
        const host=document.createElement('section');document.body.append(host);
        const tree=new FileTree(host,{message:()=>{},data:async(action,{path,cursor})=>{
          if(action==='closeDirectory'){closed.push(cursor);return;}
          reads.push(path);
          if(path.startsWith('/ui-target'))throw new Error('No such file');
          return {entries:path==='/'?[{name:'kept',attrs:{kind:'directory'}}]:[],more:false};
        }});
        for(const path of ['/','/ui-target','/ui-target/nested','/kept']){
          const node=tree.node(path);node.loaded=true;
          if(path!=='/')tree.nodes.get(path.slice(0,path.lastIndexOf('/'))||'/').children.push(path);
          if(path.startsWith('/ui-target'))node.cursor=path;
          tree.expanded.add(path);
        }
        tree.render();tree.select(tree.nodes.get('/ui-target/nested'));
        const kept=tree.row('/kept');
        let error;
        try{await tree.refreshChanged(paths&&new Set(paths),()=>true);}catch(e){error=e.message;}
        results.push({error,reads,closed:closed.sort(),cached:[...tree.nodes.keys()],expanded:tree.snapshot().expanded,
          selected:tree.selected,retained:kept===tree.row('/kept')});
        tree.dispose();host.remove();
      }
      return results;
    });
    for(const [index,result] of results.entries()){
      assert.equal(result.error,undefined);
      assert.deepEqual(result.reads,index===2?['/','/kept']:['/']);
      assert.deepEqual(result.closed,['/ui-target','/ui-target/nested']);
      assert.deepEqual(result.cached,['/','/kept']);
      assert.deepEqual(result.expanded,['/','/kept']);
      assert.equal(result.selected,'/');
      assert(result.retained);
    }
  } finally {await page.close();}
});
test('a collapsed parent defers a recursive change and a retired in-flight child cannot repopulate the tree',async()=>{
  const page=await fixture();
  try{
    await page.addScriptTag({content:fs.readFileSync('plugins/files/ui/tree.js','utf8')});
    const result=await page.evaluate(async()=>{
      const reads=[],closed=[],held=Promise.withResolvers();
      const tree=new FileTree(document.querySelector('#tree-host'),{message:()=>{},data:async(action,{path,cursor})=>{
        if(action==='closeDirectory'){closed.push(cursor);return;}
        reads.push(path);
        if(path==='/old' && tree.expanded.has('/'))return held.promise;
        return {entries:[],more:false};
      }});
      const root=tree.node('/'),child=tree.node('/old');
      root.loaded=child.loaded=true;root.children=[child.path];
      tree.expanded.add(child.path);tree.render();
      await tree.refreshChanged(new Set(['/','/old']),()=>true);
      const before=[...reads];
      tree.expanded.add('/');
      const prior=tree.load(child);
      await tree.refresh();
      const recreated=tree.node('/old');
      held.resolve({entries:[{name:'stale',attrs:{kind:'file'}}],cursor:'late',more:true});
      await prior;
      return {before,reads,closed,replaced:child!==recreated,stale:tree.nodes.has('/old/stale')};
    });
    assert.deepEqual(result,{before:[],reads:['/old','/'],closed:['late'],replaced:true,stale:false});
  }finally{await page.close();}
});
test('overflow controls stay fixed, animation merges input and direct pixels interrupt it',async()=>{
  const page=await stripFixture();
  try{
    const forward=page.locator('[data-tab-action="forward"]');await forward.waitFor();
    assert.equal(await page.locator('[data-tab-action="back"]').isDisabled(),true);
    const fixed=await page.locator('#create').boundingBox();
    await page.evaluate(()=>{strip.scroll(240);window.first=positions().left;});
    assert.equal(await page.evaluate(()=>first),0);
    await page.waitForTimeout(45);const middle=await page.evaluate(()=>positions().left);assert(middle>0&&middle<240);
    await page.evaluate(()=>{strip.scroll(240);strip.update('0');});await page.waitForTimeout(320);
    assert(Math.abs(await page.evaluate(()=>positions().left)-480)<=1,'Refresh or repeated input reset the target');
    assert.deepEqual(await page.locator('#create').boundingBox(),fixed);
    await page.evaluate(()=>{strip.scroll(500);strip.scroll(-100);});await page.waitForTimeout(320);
    assert(Math.abs(await page.evaluate(()=>positions().left)-380)<=1,'Reverse must start from the visible position');
    await page.evaluate(()=>{strip.scroll(500);window.takeover=positions().left;strip.viewport.dispatchEvent(new WheelEvent('wheel',{deltaY:7.5,deltaMode:0,cancelable:true}));});
    await page.waitForTimeout(220);assert(Math.abs(await page.evaluate(()=>positions().left-takeover)-7.5)<=1);
    const zoom=await page.evaluate(()=>!strip.viewport.dispatchEvent(new WheelEvent('wheel',{deltaY:200,ctrlKey:true,cancelable:true})));assert.equal(zoom,false);
    await page.evaluate(()=>{strip.scroll(500);strip.viewport.dispatchEvent(new WheelEvent('wheel',{deltaX:5,cancelable:true}));window.native=positions().left;});await page.waitForTimeout(200);assert.equal(await page.evaluate(()=>positions().left),await page.evaluate(()=>native));
    await page.evaluate(()=>{strip.scroll(200);strip.dispose();window.stopped=positions().left;});await page.waitForTimeout(100);assert.equal(await page.evaluate(()=>positions().left),await page.evaluate(()=>stopped));
  }finally{await page.close();}
});
test('reveal, resize, manual browsing, edge dwell and reduced motion preserve selection',async()=>{
  const page=await stripFixture();
  try{
    await page.evaluate(()=>strip.update('19'));await page.waitForTimeout(350);
    assert(Math.abs((await page.evaluate(()=>positions())).left-(await page.evaluate(()=>positions())).max)<=1);
    await page.evaluate(()=>{strip.scroll(-900,false);strip.update('19');window.browsed=positions().left;});
    await page.evaluate(()=>{document.querySelector('header').style.width='280px';});await page.waitForTimeout(100);
    assert.equal(await page.evaluate(()=>positions().left),await page.evaluate(()=>browsed));
    await page.evaluate(()=>{strip.reveal('19',false);});await page.waitForTimeout(30);
    await page.evaluate(()=>{document.querySelector('header').style.width='230px';});await page.waitForTimeout(100);
    assert.equal(await page.evaluate(()=>{const r=strip.tab('19').getBoundingClientRect(),v=strip.viewport.getBoundingClientRect();return r.left>=v.left-1&&r.right<=v.right+1;}),true,'Previously visible active tab remains visible after shrinking');
    await page.evaluate(()=>{strip.scroll(-10000,false);const r=strip.viewport.getBoundingClientRect();strip.drag({x:r.right-2,y:r.top+12});});
    await page.waitForTimeout(60);assert.equal(await page.evaluate(()=>positions().left),0);
    await page.waitForTimeout(250);assert((await page.evaluate(()=>positions().left))>20);
    await page.evaluate(()=>{strip.drag();window.end=positions().left;});await page.waitForTimeout(100);assert.equal(await page.evaluate(()=>positions().left),await page.evaluate(()=>end));
    await page.emulateMedia({reducedMotion:'reduce'});await page.evaluate(()=>{strip.scroll(10000);});assert.equal((await page.evaluate(()=>positions())).left,(await page.evaluate(()=>positions())).max);
    await page.evaluate(()=>{strip.viewport.replaceChildren();strip.update(null);});assert.equal(await page.locator('.tab-arrows').isVisible(),false);assert.equal(await page.locator('[data-tab-action="pick"]').isVisible(),false);
  }finally{await page.close();}
});
test('picker searches resource identity and preserves composition, focus and cancelled close',async()=>{
  const page=await stripFixture();
  try{
    await page.evaluate(async()=>{
      const {TabPicker}=await import('/tab-picker.ts');window.rows=[{id:'one',title:'config.yaml',detail:'/服务一/config.yaml',current:true,status:'未保存',closeLabel:'关闭'},{id:'two',title:'config.yaml',detail:'/服务二/config.yaml',closeLabel:'关闭'}];window.chosen=[];window.closeCalls=[];
      window.picker=new TabPicker(document.querySelector('[data-tab-action="pick"]'),'本组页面',()=>rows,async id=>chosen.push(id),async id=>closeCalls.push(id),()=>true,()=>{});
    });
    const input=page.locator('.tab-picker input');await input.fill('服务二');assert.equal(await page.locator('.tab-picker-row').count(),1);
    await page.evaluate(()=>{const input=document.querySelector('.tab-picker input');window.original=input;input.dispatchEvent(new CompositionEvent('compositionstart'));input.setSelectionRange(1,2);rows[1].status='错误';picker.update();});
    assert.equal(await page.evaluate(()=>document.activeElement===original&&original.selectionStart===1&&original.selectionEnd===2),true);
    await page.locator('[data-tab-picker-action="close"]').click();assert.deepEqual(await page.evaluate(()=>closeCalls),['two']);assert.equal(await page.locator('.tab-picker-row').count(),1,'Cancelled close keeps the live record');
    await input.fill('absent');assert.equal(await page.getByRole('status').textContent(),'没有匹配的标签');
    await input.fill('服务二');await input.press('ArrowDown');await page.keyboard.press('Enter');assert.deepEqual(await page.evaluate(()=>chosen),['two']);assert.equal(await page.locator('.tab-picker').count(),0);
  }finally{await page.close();}
});
test('line and page wheels normalize distance, single long labels fit without overflow controls',async()=>{
  const page=await stripFixture();
  try{
    await page.evaluate(()=>{strip.viewport.dispatchEvent(new WheelEvent('wheel',{deltaY:120,cancelable:true}));strip.viewport.dispatchEvent(new WheelEvent('wheel',{deltaY:120,cancelable:true}));window.wheelStart=positions().left;});
    assert.equal(await page.evaluate(()=>wheelStart),0,'Fast discrete wheel input still animates');await page.waitForTimeout(320);
    assert(Math.abs(await page.evaluate(()=>positions().left)-240)<=1);await page.evaluate(()=>strip.scroll(-10000,false));
    await page.evaluate(()=>strip.viewport.dispatchEvent(new WheelEvent('wheel',{deltaY:3,deltaMode:1,cancelable:true})));await page.waitForTimeout(320);
    assert(Math.abs(await page.evaluate(()=>positions().left)-96)<=1);
    const width=await page.evaluate(()=>strip.viewport.clientWidth);
    await page.evaluate(()=>strip.viewport.dispatchEvent(new WheelEvent('wheel',{deltaY:1,deltaMode:2,cancelable:true})));await page.waitForTimeout(320);
    assert(Math.abs(await page.evaluate(()=>positions().left)-96-width)<=1);
    await page.evaluate(()=>{strip.viewport.innerHTML='<div class="component-tab sd-tab" data-tab-id="long"><button role="tab"><span>'+('很长的文件名称'.repeat(20))+'</span></button><button class="sd-icon" aria-label="关闭">'+render.icon('close')+'</button></div>';strip.update('long');});
    await page.waitForTimeout(150);assert.equal(await page.locator('.tab-arrows').isVisible(),false);
    assert.equal(await page.locator('.component-tab').evaluate(n=>{const r=n.parentElement.getBoundingClientRect(),close=n.lastElementChild.getBoundingClientRect();return close.left>=r.left&&close.right<=r.right+1;}),true);
  }finally{await page.close();}
});
const dragFixture=async()=>{
  const page=await stripFixture();
  await page.evaluate(async()=>{
    const {WorkbenchDrag}=await import('/workbench-drag.ts');
    window.calls=[];window.notices=[];window.currentRevision=0;window.ackOnly=false;window.lastPreview=undefined;window.validSource=true;window.clicks=0;
    window.startGate=undefined;window.prepareGate=undefined;window.sampleGate=undefined;
    const trigger=document.querySelector('[role="tab"]');window.trigger=trigger;
    const frame=document.createElement('iframe');frame.srcdoc='<body>Terminal content</body>';frame.style.cssText='display:block;width:350px;height:240px;border:0';document.querySelector('#chrome').append(frame);
    window.drag=new WorkbenchDrag(async(command,args)=>{
      calls.push({command,args});
      if(command==='workspace_drag_start')await startGate;
      if(command==='workspace_drag_sample'){
        const revision=++currentRevision;await sampleGate;
        drag.receive({kind:'update',revision,token:args.token,target:{kind:'strip',windowId:'main',index:0},point:args.localPoint});
      }
      if(command==='workspace_drag_release'||command==='workspace_drag_finish'&&args.cancel){const end={kind:'end',revision:++currentRevision,token:args.token};if(!ackOnly)drag.receive(end);return end;}
    },message=>notices.push(message),preview=>{window.lastPreview=preview;strip.drag(preview.kind==='strip'?preview.point:undefined);});
    trigger.addEventListener('click',()=>clicks++);
    trigger.addEventListener('pointerdown',event=>drag.begin(event,{workspaceId:'w',scope:{kind:'view',id:'terminal'},trigger,label:'Terminal',threshold:6,valid:()=>validSource,prepare:async()=>{await prepareGate;}}));
    window.inspect=()=>({busy:drag.busy,body:document.body.classList.contains('workbench-dragging'),ghost:!!document.querySelector('.workbench-drag-ghost'),calls:calls.map(c=>c.command),preview:lastPreview?.kind});
  });
  return page;
};
const startPointerDrag=async page=>{const r=await page.locator('[role="tab"]').first().boundingBox();await page.mouse.move(r.x+20,r.y+10);await page.mouse.down();await page.mouse.move(r.x+40,r.y+10);return r;};

test('preview end before first update, reordered updates and old settle cannot revive or erase a new drag',async()=>{
  const page=await dragFixture();
  try{
    const result=await page.evaluate(()=>{
      const update=(revision,token)=>drag.receive({kind:'update',revision,token,target:{kind:'strip',windowId:'main',index:0},point:{x:10,y:10}});
      drag.receive({kind:'end',revision:2,token:'a'});update(1,'a');const first=lastPreview?.kind;
      update(4,'b');drag.receive({kind:'end',revision:2,token:'a'});const newer=lastPreview.kind;
      drag.receive({kind:'end',revision:5,token:'b'});update(3,'b');const ended=lastPreview.kind;
      return {first,newer,ended};
    });assert.deepEqual(result,{first:undefined,newer:'strip',ended:'invalid'});
  }finally{await page.close();}
});

test('host selection excludes plugin surfaces while cross-origin text, fields and host diagnostics remain selectable',async()=>{
  const page=await fixture();
  try{
    await page.setViewportSize({width:900,height:650});
    await page.route('http://selection-plugin.invalid/**',route=>route.fulfill({contentType:'text/html',body:'<body><p>Plugin text stays selectable</p><input value="editable text"></body>'}));
    await page.evaluate(async()=>{
      const css=document.createElement('link');css.rel='stylesheet';css.href='/components.css';document.head.append(css);await new Promise(resolve=>css.onload=resolve);
      const host=document.querySelector('#chrome');host.innerHTML='<section class="server-workbench" style="height:160px"><header class="component-tabs" tabindex="0">Tool title</header><div class="workspace-empty"><p>Readable explanation</p></div><div class="unavailable-tool"><span>Unavailable tool explanation</span></div></section><div class="component-surfaces" style="top:170px;height:240px"><div class="component-surface" style="inset:0"><iframe src="http://selection-plugin.invalid/"></iframe></div></div><p id="host-text" style="position:absolute;top:430px">Host log text stays selectable</p><input id="host-field" value="host editable text" style="position:absolute;top:470px">';
    });
    const frame=page.locator('iframe');await frame.contentFrame().locator('p').waitFor();
    const {assertWorkbenchSelection}=await import('./workbench-selection-fixture.mjs');
    await assertWorkbenchSelection(page,page.locator('.server-workbench'),frame);
    const select=async locator=>{const r=await locator.boundingBox();await locator.click();await page.mouse.move(r.x+2,r.y+r.height/2);await page.mouse.down();await page.mouse.move(r.x+160,r.y+r.height/2,{steps:10});await page.mouse.up();};
    await select(frame.contentFrame().locator('p'));assert.match(await frame.contentFrame().locator('p').evaluate(el=>el.ownerDocument.getSelection().toString()),/Plugin text/);
    const field=frame.contentFrame().locator('input');await field.click();await page.keyboard.press('ControlOrMeta+A');assert.equal(await field.evaluate(el=>el.selectionEnd-el.selectionStart),13);
    await select(page.locator('#host-text'));assert.match(await page.evaluate(()=>getSelection().toString()),/Host log text/);
    await page.locator('#host-field').click();await page.keyboard.press('ControlOrMeta+A');assert.equal(await page.locator('#host-field').evaluate(el=>el.selectionEnd-el.selectionStart),18);
    for(const selector of ['.workspace-empty p','.unavailable-tool span']){await select(page.locator(selector));assert((await page.evaluate(()=>getSelection().toString())).length>5,selector);}
    await page.evaluate(()=>{const error=document.createElement('div');error.className='component-error';error.innerHTML='<p>Readable error details</p><button>Retry</button>';document.querySelector('.component-surface').append(error);});
    await select(page.locator('.component-error p'));assert.match(await page.evaluate(()=>getSelection().toString()),/Readable error/);
    await page.evaluate(()=>getSelection().removeAllRanges());
    const r=await page.locator('.component-tabs').boundingBox();await page.mouse.move(r.x+100,r.y+10);await page.mouse.down();await page.mouse.move(r.x+103,r.y+10);await page.mouse.up();assert.equal(await page.evaluate(()=>getSelection().toString()),'');
  }finally{await page.close();}
});

test('release over terminal iframe below threshold stays a click and hover cannot start dragging',async()=>{
  const page=await dragFixture();
  try{
    const r=await page.locator('[role="tab"]').first().boundingBox(),frame=await page.locator('iframe').boundingBox();
    await page.mouse.move(r.x+20,r.y+r.height-2);await page.mouse.down();await page.mouse.move(r.x+20,frame.y+1);await page.mouse.up();
    await page.mouse.move(r.x+50,r.y+5);await page.mouse.move(frame.x+100,frame.y+50);
    assert.deepEqual(await page.evaluate(()=>({busy:drag.busy,starts:calls.filter(c=>c.command==='workspace_drag_start').length,body:inspect().body,clicks})),{busy:false,starts:0,body:false,clicks:1});
    await page.locator('[role="tab"]').first().click();assert.equal(await page.evaluate(()=>clicks),2);
  }finally{await page.close();}
});

test('cancel while native start is pending cleans immediately and late start never samples or commits',async()=>{
  const page=await dragFixture();
  try{
    await page.evaluate(()=>{startGate=new Promise(resolve=>window.releaseStart=resolve);});await startPointerDrag(page);
    await page.keyboard.press('Escape');assert.deepEqual(await page.evaluate(()=>({body:inspect().body,ghost:inspect().ghost})),{body:false,ghost:false});
    await page.mouse.up();await page.evaluate(()=>releaseStart());await page.waitForFunction(()=>!drag.busy);
    assert.deepEqual(await page.evaluate(()=>inspect().calls),['workspace_drag_start','workspace_drag_finish']);assert.equal(await page.evaluate(()=>calls.at(-1).args.cancel),true);
    await page.locator('[role="tab"]').first().click();assert.equal(await page.evaluate(()=>clicks),1,'The next independent click is not suppressed');
  }finally{await page.close();}
});

test('failed native start cleans its known token once and reports one failure',async()=>{
  const page=await dragFixture();
  try{
    await page.evaluate(()=>{startGate=new Promise((resolve,reject)=>window.failStart=()=>reject(new Error('injected start failure')));});
    await startPointerDrag(page);await page.evaluate(()=>failStart());await page.waitForFunction(()=>!drag.busy);await page.mouse.up();
    assert.deepEqual(await page.evaluate(()=>inspect().calls),['workspace_drag_start','workspace_drag_finish']);
    assert.equal(await page.evaluate(()=>notices.length),1);assert.equal(await page.evaluate(()=>inspect().body),false);
  }finally{await page.close();}
});

test('release freezes final pointerup, stops scrolling before prepare and failed prepare always cancels core state',async()=>{
  const page=await dragFixture();
  try{
    await page.evaluate(()=>{prepareGate=new Promise((resolve,reject)=>window.failPrepare=()=>reject(new Error('injected save failure')));});
    const r=await startPointerDrag(page);await page.mouse.move(345,r.y+10);await page.waitForTimeout(200);await page.mouse.up();
    await page.waitForFunction(()=>calls.some(c=>c.command==='workspace_drag_release'));
    assert.equal(await page.evaluate(()=>inspect().body),false);const stopped=await page.evaluate(()=>positions().left);
    await page.mouse.move(80,240);await page.waitForTimeout(150);assert.equal(await page.evaluate(()=>positions().left),stopped);
    await page.evaluate(()=>failPrepare());await page.waitForFunction(()=>!drag.busy);
    assert.equal(await page.evaluate(()=>calls.find(c=>c.command==='workspace_drag_release').args.localPoint.x),345);
    assert.equal(await page.evaluate(()=>calls.at(-1).args.cancel),true);assert.equal(await page.evaluate(()=>calls.filter(c=>c.command==='workspace_drag_finish'&&!c.args.cancel).length),0);
  }finally{await page.close();}
});

test('blur, hidden host, lost buttons and invalid source all cancel with no late sample resurrection',async()=>{
  for(const reason of ['blur','hidden','buttons','source','dispose','receipt']){
    const page=await dragFixture();
    try{
      await page.evaluate(()=>{sampleGate=new Promise(resolve=>window.releaseSample=resolve);});await startPointerDrag(page);await page.waitForFunction(()=>calls.some(c=>c.command==='workspace_drag_sample'));
      await page.evaluate(reason=>{
        if(reason==='receipt'){ackOnly=true;drag.cancel();}
        if(reason==='blur')dispatchEvent(new Event('blur'));
        if(reason==='hidden')drag.setVisible(false);
        if(reason==='buttons')trigger.dispatchEvent(new PointerEvent('pointermove',{bubbles:true,pointerId:1,isPrimary:true,buttons:0}));
        if(reason==='source'){validSource=false;drag.validate();}
        if(reason==='dispose')drag.dispose();
      },reason);
      assert.equal(await page.evaluate(()=>inspect().body),false,reason);await page.mouse.up();await page.evaluate(()=>releaseSample());await page.waitForFunction(()=>!drag.busy);
      assert.equal(await page.evaluate(()=>inspect().preview),'invalid',reason);assert.equal(await page.evaluate(()=>calls.filter(c=>c.command==='workspace_drag_sample').length),1,reason);
      assert.equal(await page.evaluate(()=>calls.at(-1).args.cancel),true,reason);
    }finally{await page.close();}
  }
});

test('form refresh preserves supported selections and direction without transferring values or outside focus',async()=>{
  const page=await fixture();
  try{
    const results=await page.evaluate(()=>{
      const host=document.querySelector('#chrome'),cases=[];
      const markup=(kind,value='abcdef',attrs='')=>kind==='textarea'?`<textarea id="field" ${attrs}>${value}</textarea>`:`<input id="field" type="${kind}" value="${value}" ${attrs}>`;
      for(const kind of ['text','search','password','tel','url','textarea'])for(const direction of ['forward','backward','none']){
        host.innerHTML=markup(kind)+'<span>before</span>';
        const old=host.querySelector('#field');old.focus();old.setSelectionRange(1,4,direction);
        const expected=[old.selectionStart,old.selectionEnd,old.selectionDirection];
        render.replace(host,markup(kind)+'<span>after</span>');
        const current=host.querySelector('#field');
        cases.push({kind,direction,expected,focused:document.activeElement===current,selection:[current.selectionStart,current.selectionEnd,current.selectionDirection],value:current.value});
      }
      host.innerHTML=markup('password');host.firstElementChild.focus();host.firstElementChild.setSelectionRange(1,4,'backward');
      render.replace(host,markup('password','x'));
      const shortened={value:host.firstElementChild.value,selection:[host.firstElementChild.selectionStart,host.firstElementChild.selectionEnd]};
      const outside=document.createElement('input');outside.id='field';outside.value='outside';document.body.prepend(outside);
      host.innerHTML=markup('text');host.firstElementChild.focus();host.firstElementChild.setSelectionRange(1,4);
      render.replace(host,markup('text')+'<span>scoped target</span>');
      const scoped=document.activeElement===host.firstElementChild;
      outside.focus();outside.setSelectionRange(2,5,'backward');render.replace(host,markup('text','new entity'));
      const outsideKept=document.activeElement===outside&&outside.selectionStart===2&&outside.selectionEnd===5&&outside.selectionDirection==='backward';
      outside.remove();
      const changes=[];
      for(const next of [markup('number','12345'),markup('checkbox'),'<select id="field"><option>one</option></select>',markup('password','abcdef','disabled'),'<span>removed</span>','<input value="new entity">']){
        host.innerHTML=markup('password');host.firstElementChild.focus();host.firstElementChild.setSelectionRange(1,4);
        render.replace(host,next);changes.push({html:next,focused:document.activeElement===host.firstElementChild,value:host.firstElementChild.value});
      }
      host.innerHTML='<input value="abcdef">';host.firstElementChild.focus();host.firstElementChild.setSelectionRange(1,4);
      render.replace(host,'<input value="different">');
      return {cases,shortened,scoped,outsideKept,changes,noIdFocused:document.activeElement===host.firstElementChild,noIdValue:host.firstElementChild.value};
    });
    for(const row of results.cases){assert.equal(row.focused,true,row.kind);assert.deepEqual(row.selection,row.expected,row.kind);assert.equal(row.value,'abcdef');}
    assert.deepEqual(results.shortened,{value:'x',selection:[1,1]});
    assert.equal(results.scoped,true);assert.equal(results.outsideKept,true);
    assert.deepEqual(results.changes.map(row=>row.focused),[false,false,false,true,false,false]);
    assert.equal(results.noIdFocused,true);assert.equal(results.noIdValue,'different');
  }finally{await page.close();}
});

test('nested layout reserves usable group dimensions and clamps without changing saved proportions',async()=>{
  const page=await fixture();
  try {
    const result=await page.evaluate(async()=>{
      const {centerMinimum,effectiveRatio,ratioBounds,withSplit}=await import('/center-layout.ts');
      const tree={type:'split',id:'root',axis:'x',ratio:.1,first:{type:'group',groupId:'a'},second:{type:'split',id:'lower',axis:'y',ratio:.5,first:{type:'group',groupId:'b'},second:{type:'group',groupId:'c'}}};
      return {minimum:centerMinimum(tree),bounds:ratioBounds(tree,1006,800),effective:effectiveRatio(tree,1006,800),saved:tree.ratio,extra:centerMinimum(withSplit(tree,'a','x'))};
    });
    assert.deepEqual(result,{minimum:{width:566,height:366},bounds:{min:.28,max:.72},effective:.28,saved:.1,extra:{width:852,height:366}});
  } finally {await page.close();}
});

test('workspace menu follows a right-edge anchor when the open window shrinks',async()=>{
  const page=await fixture();
  try{
    await page.setViewportSize({width:1100,height:720});
    await page.evaluate(async()=>{
      const {Workspaces}=await import('/workspaces.ts');
      const anchor=document.createElement('button');anchor.textContent='菜单';anchor.style.cssText='position:fixed;right:12px;top:56px;width:32px;height:32px';document.body.append(anchor);
      window.workspaceMenu=Object.create(Workspaces.prototype);
      Object.assign(workspaceMenu,{components:{hostTabTarget:()=>undefined,cancelSidebarGestures:()=>{}},drag:{cancel:async()=>{}},moving:new Set(),tabs:document.querySelector('#chrome'),state:{window:{id:'main'},workspaces:[{context:{workspaceId:'one'}}]}});
      workspaceMenu.openMenu('one',anchor);
    });
    await page.locator('.workspace-menu').waitFor();
    await page.setViewportSize({width:720,height:480});
    await page.waitForFunction(()=>{const menu=document.querySelector('.workspace-menu'),r=menu?.getBoundingClientRect();return r&&r.left>=7&&r.right<=innerWidth-7&&r.bottom<=innerHeight-7;},null,{timeout:3000});
  }finally{await page.close();}
});
test('SVG refresh preserves the pressed button, focus and one real click',async()=>{
  const page=await fixture();
  try{
    await page.evaluate(()=>{window.clicks=0;const host=document.querySelector('#chrome');window.html='<button class="sd-icon" data-component-action="toggle" data-key="files">'+render.icon('folder')+'</button>';render.replace(host,html);window.pressed=host.firstChild;host.onclick=()=>clicks++;});
    const r=await page.locator('#chrome button').boundingBox();await page.mouse.move(r.x+r.width/2,r.y+r.height/2);await page.mouse.down();
    await page.evaluate(()=>render.replace(document.querySelector('#chrome'),html));
    assert.equal(await page.evaluate(()=>pressed.isConnected&&document.activeElement===pressed),true);
    await page.mouse.up();assert.equal(await page.evaluate(()=>clicks),1);
    await page.evaluate(()=>{document.querySelector('#chrome').firstChild.textContent='external update';render.replace(document.querySelector('#chrome'),html);});
    assert.equal(await page.locator('#chrome svg').count(),1);
  }finally{await page.close();}
});
test('chrome updates preserve unrelated controls and defer reordering until click completes',async()=>{
  const page=await fixture();
  try{
    await page.evaluate(()=>{const button=(key,label)=>'<button data-component-action="select" data-key="'+key+'">'+label+'</button>';window.beforeHTML=button('one','One')+button('two','Two');window.afterHTML=button('new','New')+button('one','Changed')+button('two','Two');const host=document.querySelector('#chrome');render.patchChrome(host,beforeHTML);window.first=host.children[0];window.second=host.children[1];window.clicks=0;host.onclick=()=>clicks++;});
    await page.locator('#chrome button').first().hover();await page.mouse.down();
    await page.evaluate(()=>render.patchChrome(document.querySelector('#chrome'),afterHTML));
    assert.equal(await page.evaluate(()=>first.isConnected&&first.textContent==='One'),true);
    await page.mouse.up();await page.waitForFunction(()=>first.textContent==='Changed');
    assert.equal(await page.evaluate(()=>clicks===1&&document.querySelector('[data-key="two"]')===second),true);
    await page.locator('[data-key="two"]').hover();await page.mouse.down();await page.mouse.move(350,160);await page.mouse.up();assert.equal(await page.evaluate(()=>clicks),1);
  }finally{await page.close();}
});

test('nested entity keys keep controls scoped and disposed regions cannot repaint',async()=>{
  const page=await fixture();
  try{
    const result=await page.evaluate(async()=>{
      const {updateDOM,DomRegion}=await import('/dom-update.ts');const host=document.querySelector('#tree-host');
      const group=id=>`<section data-group="${id}"><button data-component-action="create">${id}</button></section>`;
      updateDOM(host,group('a')+group('b'));const a=host.querySelector('[data-group=a]'),b=host.querySelector('[data-group=b]'),buttons=[a.firstChild,b.firstChild];
      updateDOM(host,`<div data-split="outer">${group('b')}<div data-split="inner">${group('a')}</div></div>`);
      const retained=[a,b].every(node=>node===host.querySelector(`[data-group="${node.dataset.group}"]`))&&a.firstChild===buttons[0]&&b.firstChild===buttons[1];
      const signals=[];const original=document.addEventListener.bind(document);document.addEventListener=(name,listener,options)=>{if(options?.signal)signals.push(options.signal);return original(name,listener,options);};
      const nodes=[];for(let i=0;i<20;i++){
        const root=document.createElement('div');root.innerHTML='<button>before</button>';document.body.append(root);nodes.push(root);
        const region=new DomRegion(root);root.firstChild.dispatchEvent(new PointerEvent('pointerdown',{bubbles:true,button:0,pointerId:1}));region.update(root,'<button>late</button>');document.dispatchEvent(new PointerEvent('pointerup',{pointerId:1}));region.dispose();root.remove();
      }
      document.addEventListener=original;await new Promise(resolve=>setTimeout(resolve,20));
      return {retained,disposed:signals.length===60&&signals.every(signal=>signal.aborted),unchanged:nodes.every(node=>node.textContent==='before')};
    });
    assert.deepEqual(result,{retained:true,disposed:true,unchanged:true});
  }finally{await page.close();}
});

test('host draft close waits for final composition and reports only changed values',async()=>{
  const page=await fixture();
  try{
    const result=await page.evaluate(async()=>{
      const {HostDrafts}=await import('/host-drafts.ts'),{core}=await import('/core.ts');
      const snapshot={preferences:{updateNetwork:{revision:0,fallbackEnabled:true,disabledBuiltins:[],customMirrors:[]}},plugins:[{manifest:{id:'one',name:'One',updateSource:{repository:'owner/repo',tagPrefix:'v'}}}]};
      const state={busy:new Set(),sourceDrafts:{}};const drafts=new HostDrafts(()=>snapshot,state,()=>{});
      const input=document.createElement('input');document.body.append(input);input.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true}));let flushed=false;
      const pending=drafts.flushInputs().then(()=>flushed=true);await Promise.resolve();const waited=!flushed;
      input.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true}));drafts.input('one','repository','owner/edited');await pending;
      const collected=await drafts.closeInputs('collect');let writes=0;
      core.updateSource=async()=>{writes++;throw new Error('save failed');};
      let failed=false;try{await drafts.closeInputs('save');}catch{failed=true;}
      const retained=state.sourceDrafts.one.repository==='owner/edited';
      await drafts.closeInputs('discard');const clean=(await drafts.closeInputs('collect')).length===0;
      drafts.input('one','repository','owner/repo');const unchanged=(await drafts.closeInputs('collect')).length===0;
      drafts.dispose();return {waited,flushed,count:collected.length,failed,retained,writes,clean,unchanged};
    });
    assert.deepEqual(result,{waited:true,flushed:true,count:1,failed:true,retained:true,writes:1,clean:true,unchanged:true});
  }finally{await page.close();}
});

test('update progress preserves wheel scrolling and expanded notes',async()=>{
  const page=await fixture();
  try{
    await page.setViewportSize({width:1100,height:720});
    await page.evaluate(async()=>{
      await import('/style.css');
      const {maintenance}=await import('/views.ts');const {updateDOM:renderUpdatesSettings}=await import('/dom-update.ts');
      const host=document.querySelector('#chrome');host.style.cssText='display:flex;width:940px;height:560px';
      window.updateSnapshot={version:'0.1.0',target:'x86_64-pc-windows-msvc',preferences:{},plugins:Array.from({length:12},(_,i)=>({manifest:{id:'test.'+i,name:'插件 '+i,version:'0.1.0',target:'x86_64-pc-windows-msvc',updateSource:{repository:'test/plugins'}},enabled:true}))};
      window.updateView={updates:Object.fromEntries(updateSnapshot.plugins.map(p=>[p.manifest.id,{id:p.manifest.id,phase:'downloading',version:'0.2.0',notes:'# 更新说明\n\n'+Array.from({length:20},(_,i)=>'- 改进 '+i).join('\n'),downloadedBytes:1048576,totalBytes:104857600,error:null}])),excludedUpdates:new Set(),busy:new Set(),updateOverview:{busy:true,checking:false}};
      window.refreshUpdates=()=>renderUpdatesSettings(host,maintenance(updateSnapshot,updateView,'updates'));refreshUpdates();
    });
    const scroller=page.locator('.maintenance-page');
    await scroller.evaluate(node=>node.scrollTop=350);
    await scroller.hover();await page.mouse.wheel(0,300);
    await page.evaluate(()=>{updateView.updates['test.0'].downloadedBytes+=1048576;refreshUpdates();});
    await page.waitForTimeout(150);
    assert((await scroller.evaluate(node=>node.scrollTop))>=649,'Download progress interrupted a wheel scroll');
    await scroller.locator('.update-release-notes summary').first().click();
    await scroller.evaluate(node=>node.scrollTop=600);
    await page.evaluate(()=>{updateView.updates['test.0'].downloadedBytes+=1048576;refreshUpdates();});
    assert.equal(await scroller.evaluate(node=>node.scrollTop),600);
    assert.equal(await scroller.locator('.update-release-notes').first().evaluate(node=>node.open),true);
  }finally{await page.close();}
});

const installFileUi=async surface=>{
  await surface.addStyleTag({content:fs.readFileSync('plugins/files/ui/style.css','utf8')});
  await surface.addScriptTag({content:menuAsset});
  await surface.addScriptTag({content:fs.readFileSync('plugins/files/ui/tree.js','utf8')});
  await surface.addScriptTag({content:fs.readFileSync('plugins/files/ui/transfer.js','utf8')});
};

async function fileHandoffFixture(){
  const page=await fixture();
  await installFileUi(page);
  await page.route('**/__files__/**',route=>{
    const name=new URL(route.request().url()).pathname.slice('/__files__/'.length);
    const body=name==='sdk/state.js'?'export class SharedState {watch(){return {dispose(){}}} dispose(){}}':
      name==='file-editor/open.js'?'export function openRemoteFile(){}':fs.readFileSync('plugins/files/ui/'+name);
    return route.fulfill({contentType:'text/javascript',body});
  });
  await page.evaluate(async()=>{
    document.querySelector('#tree-host').id='root';
    window.emit=(name,detail={})=>dispatchEvent(new CustomEvent('sodeck:'+name,{detail}));
    window.replies=[];window.saved=[];window.stat=Promise.withResolvers();
    window.sodeck={
      prepared:()=>{window.filesReady=true;},
      flushed:(id,error)=>replies.push([id,!!error]),
      request:async(method,args)=>{
        if(method==='read')return {revision:'1',changeRevision:'1',tasks:[]};
        if(method==='event'&&args.action==='navigation'){
          saved.push(args.state.selected);
          return window.write?.promise;
        }
        if(args.action==='home')return {path:'/'};
        if(args.action==='list')return {entries:[{name:'late.txt',attrs:{kind:'file'}}]};
        if(args.action==='stat'&&args.path==='/')return {path:'/',attrs:{kind:'directory'}};
        if(args.action==='stat'&&args.path==='/late.txt'){window.locating=true;return stat.promise;}
        throw new Error('Unexpected '+method+' '+args.action);
      }
    };
    await import('/__files__/view.js');
    emit('mount',{viewType:'files',data:{fileId:'files'},context:{workspaceId:'w'},capabilities:{viewRead:true,viewChanged:true}});
  });
  await page.waitForFunction(()=>window.filesReady);
  return page;
}
test('file handoff freezes manual navigation before a late stat can change selection',async()=>{
  const page=await fileHandoffFixture();
  try{
    await page.evaluate(()=>{
      emit('surfaceReady');
      const input=document.querySelector('.pathbar input');
      input.value='/late.txt';input.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter'}));
      emit('flush',{id:'freeze',freeze:true});
    });
    await page.waitForFunction(()=>window.locating&&replies.length);
    await page.evaluate(()=>stat.resolve({path:'/late.txt',attrs:{kind:'file'}}));
    assert.equal(await page.locator('.tree-row[aria-selected=true]').getAttribute('data-path'),'/');
    assert.deepEqual(await page.evaluate(()=>({saved,replies})),{saved:['/'],replies:[['freeze',false]]});
  }finally{await page.close();}
});
test('file handoff cancellation immediately rejects only the original flush and permits the next',async()=>{
  const page=await fileHandoffFixture();
  try{
    await page.evaluate(()=>{
      window.write=Promise.withResolvers();
      emit('surfaceReady');emit('flush',{id:'old',freeze:true});
    });
    await page.waitForFunction(()=>saved.length===1);
    assert.deepEqual(await page.evaluate(()=>{
      emit('transferCancelled');
      return {replies,inert:document.querySelector('#root').inert};
    }),{replies:[['old',true]],inert:false});
    await page.evaluate(()=>{
      document.querySelector('[data-path="/late.txt"]').click();
      emit('flush',{id:'new',freeze:true});
      write.resolve();
    });
    await page.waitForFunction(()=>replies.length>=2);
    assert.deepEqual(await page.evaluate(()=>({saved,replies,inert:document.querySelector('#root').inert})),
      {saved:['/','/late.txt'],replies:[['old',true],['new',false]],inert:true});
  }finally{await page.close();}
});
const fileFixture=async(inFrame=false)=>{
  const page=await fixture();
  let surface=page;
  if(inFrame){await page.setViewportSize({width:900,height:700});await page.evaluate(()=>{document.body.innerHTML='<iframe id="files" src="/__interactions__" style="position:fixed;left:40px;top:30px;width:600px;height:540px;border:0"></iframe>';});surface=await page.frameLocator('#files').owner().elementHandle().then(handle=>handle.contentFrame());await surface.waitForFunction(()=>window.render);page.fileSurface=surface;}
  await installFileUi(surface);
  const taskGroups=await surface.evaluate(async()=>{
    const host=document.createElement('div');document.body.append(host);
    const tasks=['completed','failed','partial','needsReview','awaitingConflict','running'].map((state,index)=>({id:String(index),state,kind:'upload',completed:1,failed:state==='failed'?1:0,skipped:0,bytes:0}));
    const panel=new FileTransfers({mount:{capabilities:{viewRead:true,viewChanged:true}},host,request:async()=>({revision:'1',changeRevision:'1',tasks}),message:()=>{}});await panel.activate();
    const first={attention:panel.groups.attention.list.childElementCount,active:panel.groups.active.list.childElementCount,completed:panel.groups.completed.list.childElementCount,collapsed:!panel.groups.completed.group.open};
    panel.groups.completed.group.open=true;await panel.readCurrent();first.expanded=panel.groups.completed.group.open;
    panel.dispose();host.remove();return first;
  });
  assert.deepEqual(taskGroups,{attention:4,active:1,completed:1,collapsed:true,expanded:true},'Only successful tasks collapse; review/failure/conflict stay visible');
  await surface.evaluate(async()=>{
    window.operations=[];window.clipboard={revision:'1',hasFiles:false};window.remote={remote:false,reason:'没有可粘贴的文件'};
    window.sodeckClipboard={writeText:async text=>{clipboard={revision:String(Number(clipboard.revision)+1),hasFiles:false};operations.push(['path',text]);}};
    window.menuQueries=[];
    const transfers=new FileTransfers({mount:{capabilities:{viewRead:true,viewChanged:true}},host:document.createElement('div'),request:async(method,query)=>{
      if(query.action==='clipboardStatus'){menuQueries.push({method,...query});return {...remote};}
      return {revision:'1',changeRevision:'1',tasks:[]};
    }});
    await transfers.activate();
    Object.assign(transfers,{
      target:()=>tree.targetDirectory(),message:()=>{},
      data:async action=>{
        if(action==='input.revision'){menuQueries.push(action);return {...clipboard};}
        if(action==='stat'){menuQueries.push(action);return {attrs:{kind:'directory'}};}
        if(action==='input.clipboard')return {inputId:'local',revision:clipboard.revision};
        return {};
      },
      event:async args=>{
        if(args.action==='clipboardStatus')throw new Error('Clipboard queries must not use the event bridge');
        if(args.action==='pasteEntries')return {selectionId:args.selectionId,kind:'copy'};
        return {};
      },
      start:async params=>operations.push(['start',params]),download:async roots=>operations.push(['download',roots]),
      copy:async roots=>operations.push(['copy',roots]),mutate:async(kind,roots,target)=>operations.push([kind,roots,target])
    });
    window.transfers=transfers;
    window.tree=new FileTree(document.querySelector('#tree-host'),{data:transfers.data,event:async()=>{},request:async()=>{},download:()=>{},message:()=>{},transfers});
    const root=tree.node('/home'),dir=tree.node('/home/dw'),file=tree.node('/home/config.txt',{kind:'file',size:12});
    root.children=[dir.path,file.path];root.loaded=dir.loaded=true;tree.rootPath='/home';tree.expanded.add('/home');tree.selected=dir.path;tree.selection=new Set([dir.path]);tree.render();
    window.openMenu=(kind='directory')=>{const n=kind==='blank'?null:tree.nodes.get(kind==='file'?'/home/config.txt':'/home/dw');if(n){tree.selected=n.path;tree.selection=new Set([n.path]);}tree.showMenu(n,180,130);};
    window.sodeck={};
    document.querySelector('#tree-host').style.height='430px';document.querySelector('#tree-host').style.display='flex';
  });
  if(inFrame)await surface.addStyleTag({content:'html,body{height:100%;overflow:hidden}#tree-host{height:100%!important}'});
  return page;
};
test('file menu reads only on demand, coalesces signals and rechecks on paste',async()=>{
  const page=await fileFixture();
  try{
    await page.clock.install();
    await page.evaluate(()=>openMenu());
    await page.clock.fastForward(300000);
    const status=revision=>({method:'read',action:'clipboardStatus',revision,targetPath:'/home/dw'});
    const initial=['input.revision','stat',status('1')];
    assert.deepEqual(await page.evaluate(()=>menuQueries),initial);
    await page.evaluate(()=>{
      const data=transfers.data;
      window.held=Promise.withResolvers();
      transfers.data=async action=>{
        const result=await data(action);
        if(action==='input.revision'){transfers.data=data;await held.promise;}
        return result;
      };
      dispatchEvent(new Event('focus'));
      clipboard={revision:'2',hasFiles:true};
      for(let i=0;i<10;i++)dispatchEvent(new Event('sodeck:fileClipboardChanged'));
      held.resolve();
    });
    const paste=page.getByRole('menuitem',{name:'粘贴',exact:true});
    await page.waitForFunction(()=>!document.querySelector('.tree-menu .paste').parentElement.disabled);
    assert.deepEqual(await page.evaluate(()=>menuQueries),[...initial,'input.revision','input.revision',status('2')]);
    await page.evaluate(()=>{
      window.notices=[];tree.message=text=>notices.push(text);
      clipboard={revision:'3',hasFiles:true};
    });
    await paste.click();
    await page.waitForFunction(()=>notices.length);
    assert.deepEqual(await page.evaluate(()=>operations),[]);
    assert.deepEqual(await page.evaluate(()=>menuQueries.slice(-3)),['input.revision','stat',status('3')]);
    const count=await page.evaluate(()=>menuQueries.length);
    await page.evaluate(()=>{
      openMenu('file');
      for(const type of ['focus','sodeck:fileClipboardChanged','sodeck:resumed'])dispatchEvent(new Event(type));
    });
    await page.clock.fastForward(300000);
    assert.equal(await page.evaluate(()=>menuQueries.length),count);
  }finally{await page.close();}
});
test('file menus, native inputs and drag work retire on hide, freeze and disposal',async()=>{
  const page=await fileFixture();
  try{
    const result=await page.evaluate(async()=>{
      const events=[];
      const data=transfers.data;
      for(const transition of ['visibility','freeze']){
        const held=Promise.withResolvers();
        transfers.data=(action,args)=>action==='input.revision'?held.promise:data(action,args);
        openMenu();
        const old=tree.menu.querySelector('.paste').parentElement;
        transfers[transition](transition==='freeze');tree.suspendInteractions();
        await transfers[transition](transition!=='freeze');
        held.resolve({revision:'old',hasFiles:true});
        await new Promise(resolve=>setTimeout(resolve,0));
        dispatchEvent(new Event('sodeck:fileClipboardChanged'));
        events.push([tree.menu===null,old.disabled,menuQueries.length]);
      }
      const held=Promise.withResolvers(),released=Promise.withResolvers();
      transfers.data=(action,args)=>{
        if(action==='input.drop')return held.promise;
        if(action==='input.release')released.resolve(args.inputId);
        return data(action,args);
      };
      const rect=tree.row('/home/dw').getBoundingClientRect();
      const point={x:rect.left+10,y:rect.top+rect.height/2};
      tree.nativeDrop({...point,dropType:'drop',dropId:'input'});
      transfers.visibility(false);tree.suspendInteractions();await transfers.visibility(true);
      held.resolve({inputId:'old-drop'});
      events.push(await released.promise);
      tree.nativeDrop({...point,dropType:'over'});
      events.push([!!tree.dropTimer,!!tree.dropScroll]);
      tree.suspendInteractions();
      const edge=tree.tree.getBoundingClientRect();
      tree.nativeDrop({x:edge.left+10,y:edge.top+4,dropType:'over'});
      events.push(!!tree.dropScroll);
      tree.dispose();
      tree.nativeDrop({...point,dropType:'over'});
      events.push([!!tree.dropTimer,!!tree.dropScroll,!!document.querySelector('.drop-target'),operations.length]);
      return events;
    });
    assert.deepEqual(result,[[true,true,1],[true,true,2],'old-drop',[true,false],true,[false,false,false,0]]);
  }finally{await page.close();}
});
test('file mount changes update only affected rows and survive tree row reuse',async()=>{
  const page=await fileFixture();
  try{
    const result=await page.evaluate(()=>{
      const row=tree.row('/home/dw'), root=tree.row('/home');
      const publish=(label,detail)=>tree.setMounts(new Map([
        ['/home',{label:'root',detail:'unchanged'}],['/home/dw',{label,detail}]
      ]));
      publish('data','first');
      const observer=new MutationObserver(()=>{});
      observer.observe(tree.tree,{subtree:true,attributes:true,childList:true});
      const changed=()=>observer.takeRecords().filter(r=>r.target!==tree.tree).map(r=>r.target.closest('.tree-row')?.dataset.path);
      const detail=row.querySelector('.mount-detail'),label=detail.firstChild;
      publish('data','first');tree.render();
      const idle=changed();
      publish('data','second');
      const touched=changed(),sameLabel=detail.firstChild===label;
      tree.expanded.add('/home/dw');tree.render();
      const reused=row===tree.row('/home/dw')&&row.title.endsWith('second')&&row.querySelector('.mount-detail')?.textContent==='data';
      tree.expanded.clear();tree.render();publish('new','latest');tree.expanded.add('/home');tree.render();
      const restored=tree.row('/home/dw').querySelector('.mount-detail').textContent;
      tree.setMounts(new Map());
      observer.disconnect();
      return {idle,touched,sameLabel,reused,restored,removed:root.title==='/home'&&!tree.tree.querySelector('.mount-row,.mount-detail')};
    });
    assert.deepEqual(result,{idle:[],touched:['/home/dw'],sameLabel:true,reused:true,restored:'new',removed:true});
  }finally{await page.close();}
});
test('file menu has real paste states, stable target, short labels and cancellable late results',async()=>{
  const page=await fileFixture();
  try{
    await page.evaluate(()=>openMenu());const paste=page.getByRole('menuitem',{name:'粘贴',exact:true});
    await page.waitForFunction(()=>document.querySelector('.tree-menu button[title="没有可粘贴的文件"]'));
    assert.equal(await paste.isDisabled(),true);
    assert.equal(await page.getByRole('menuitem',{name:'展开 / 折叠',exact:true}).count(),0);
    assert.equal(await page.getByRole('menuitem',{name:'重命名（当前后端不支持）',exact:true}).isDisabled(),true);
    assert.equal(await page.getByRole('menuitem',{name:'剪切（当前后端不支持）',exact:true}).isDisabled(),true);
    await page.evaluate(()=>{window.originalMenu=tree.menu;clipboard={revision:'2',hasFiles:true};dispatchEvent(new Event('sodeck:fileClipboardChanged'));});
    await page.waitForFunction(()=>!document.querySelector('.tree-menu button[title="正在读取剪贴板"]')&&[...document.querySelectorAll('.tree-menu button')].some(b=>b.textContent==='粘贴'&&!b.disabled));
    assert.equal(await page.evaluate(()=>tree.menu===originalMenu),true);
    await paste.click();await page.waitForFunction(()=>operations.some(op=>op[0]==='start'));
    assert.equal(await page.evaluate(()=>operations.find(op=>op[0]==='start')[1].targetPath),'/home/dw');
    await page.evaluate(()=>{clipboard={revision:'3',hasFiles:false};remote={remote:true,clipboardId:'remote-one'};openMenu();});await paste.waitFor();await page.waitForFunction(()=>[...document.querySelectorAll('.tree-menu button')].some(b=>b.textContent==='粘贴'&&!b.disabled));
    await paste.click();await page.waitForFunction(()=>operations.filter(op=>op[0]==='start').length===2);
    await page.evaluate(()=>{remote={remote:false,reason:'复制来源属于其他连接'};openMenu();});await page.waitForFunction(()=>document.querySelector('button[title="复制来源属于其他连接"]'));assert.equal(await paste.isDisabled(),true);
    await page.evaluate(()=>{tree.closeMenu();transfers.pasteState=()=>new Promise(resolve=>window.resolveOld=resolve);openMenu();tree.closeMenu();openMenu('file');resolveOld({canPaste:true});});
    assert.equal(await page.getByRole('menuitem',{name:'粘贴',exact:true}).count(),0);
    assert.equal(await page.getByRole('menuitem',{name:'新建',exact:true}).count(),0);
    await page.evaluate(()=>{tree.selection=new Set(['/home/dw','/home/config.txt']);tree.showMenu(tree.nodes.get('/home/dw'),180,130);});
    assert.equal(await page.getByRole('menuitem',{name:'重命名（当前后端不支持）',exact:true}).count(),0);assert.equal(await page.getByRole('menuitem',{name:'复制',exact:true}).count(),1);
    await page.getByRole('menuitem',{name:'复制',exact:true}).click();assert.deepEqual(await page.evaluate(()=>operations.find(op=>op[0]==='copy')[1]),['/home/dw','/home/config.txt']);
    await page.evaluate(()=>{openMenu('file');tree.nodes.get('/home').children=['/home/dw'];tree.render();});
    assert.equal(await page.getByRole('menu',{name:'文件操作',exact:true}).count(),0);
  }finally{await page.close();}
});
test('cancelled path copying does not announce success or change the file clipboard',async()=>{
  const page=await fileFixture();
  try{
    await page.evaluate(()=>{
      window.notices=[];window.clipboardChanges=0;tree.message=text=>notices.push(text);
      addEventListener('sodeck:fileClipboardChanged',()=>clipboardChanges++);
      sodeckClipboard.writeText=async()=>false;openMenu('file');
    });
    await page.getByRole('menuitem',{name:'复制路径',exact:true}).click();
    assert.deepEqual(await page.evaluate(()=>({notices,changes:clipboardChanges})),{notices:[],changes:0});
    await page.evaluate(()=>{sodeckClipboard.writeText=async()=>true;openMenu('file');});
    await page.getByRole('menuitem',{name:'复制路径',exact:true}).click();
    assert.deepEqual(await page.evaluate(()=>({notices,changes:clipboardChanges})),{notices:['路径已复制'],changes:1});
  }finally{await page.close();}
});
test('file menu frame stays visible, submenus support keyboard and small viewports scroll only vertically',async()=>{
  const page=await fileFixture();const errors=[];page.on('pageerror',error=>errors.push(error.message));
  try{
    for(const theme of ['light','dark','dopamine'])for(const [width,height]of [[400,540],[240,280]]){
      await page.setViewportSize({width,height});await page.evaluate(theme=>{document.documentElement.dataset.theme=theme;openMenu();},theme);
      await page.getByRole('menu',{name:'文件操作',exact:true}).waitFor();
      const geometry=await page.locator('.tree-menu').evaluate(menu=>{const r=menu.getBoundingClientRect(),s=getComputedStyle(menu),list=menu.querySelector('.tree-menu-list');return {left:r.left,top:r.top,right:r.right,bottom:r.bottom,x:s.overflowX,y:s.overflowY,stroke:s.borderTopWidth,horizontal:list.scrollWidth>list.clientWidth,vertical:list.scrollHeight>list.clientHeight};});
      assert.equal(geometry.x,'visible');assert.equal(geometry.y,'visible');assert.equal(geometry.horizontal,false);assert.equal(geometry.stroke,theme==='dopamine'?'2px':'1px');assert.ok(geometry.left>=7&&geometry.top>=7&&geometry.right<=width-7&&geometry.bottom<=height-7);assert.equal(geometry.vertical,height<300);
      await page.getByRole('menuitem',{name:'新建',exact:true}).focus();await page.keyboard.press('ArrowRight');
      await page.getByRole('menu',{name:'新建',exact:true}).waitFor({timeout:3000}).catch(async error=>{console.error({theme,width,height,errors,state:await page.evaluate(()=>({active:document.activeElement.outerHTML,menu:tree.menu?.outerHTML}))});throw error;});
      const sub=await page.getByRole('menu',{name:'新建',exact:true}).boundingBox();assert.ok(sub.x>=7&&sub.x+sub.width<=width-7);
      await page.keyboard.press('Escape');assert.equal(await page.getByRole('menu',{name:'新建',exact:true}).isVisible(),false);assert.equal(await page.getByRole('menu',{name:'文件操作',exact:true}).isVisible(),true);
      const upload=page.getByRole('menuitem',{name:'上传',exact:true});await upload.click();await page.getByRole('menu',{name:'上传',exact:true}).waitFor();
      const parent=await upload.boundingBox(),popup=await page.getByRole('menu',{name:'上传',exact:true}).boundingBox();
      assert.ok(popup.y+popup.height<=parent.y||popup.y>=parent.y+parent.height||popup.x+popup.width<=parent.x||popup.x>=parent.x+parent.width);
      await page.keyboard.press('Escape');
      await page.keyboard.press('Escape');assert.equal(await page.getByRole('menu',{name:'文件操作',exact:true}).isVisible(),false);
    }
    assert.deepEqual(errors,[]);
  }finally{await page.close();}
});

test('file iframe submenus flip in four directions and allow real mouse crossing and actions',async()=>{
  const page=await fileFixture(true),frame=page.fileSurface,placements=new Set();
  try{
    for(const [width,height,x,y,desiredTop]of [[600,540,12,30,null],[600,540,580,30,null],[320,200,150,5,20],[320,200,150,180,100],[180,160,90,5,10]]){
      await page.locator('#files').evaluate((node,{width,height})=>Object.assign(node.style,{width:width+'px',height:height+'px'}),{width,height});
      await page.mouse.move(850,650);
      await frame.evaluate(({x,y})=>tree.showMenu(tree.nodes.get('/home/dw'),x,y),{x,y});
      await frame.getByRole('menu',{name:'文件操作',exact:true}).waitFor();
      await frame.getByRole('menu',{name:'文件操作',exact:true}).evaluate(node=>Promise.all(node.getAnimations().map(animation=>animation.finished.catch(()=>{}))));
      const trigger=frame.getByRole('menuitem',{name:'新建',exact:true});
      if(desiredTop!==null)await trigger.evaluate((node,top)=>{const list=node.parentElement;list.scrollTop=node.offsetTop-top;},desiredTop);
      await trigger.hover();
      const sub=frame.getByRole('menu',{name:'新建',exact:true});await sub.waitFor();
      await sub.evaluate(node=>Promise.all(node.getAnimations().map(animation=>animation.finished.catch(()=>{}))));
      placements.add((await sub.getAttribute('data-placement')).split('-')[0]);
      const parent=await trigger.boundingBox(),popup=await sub.boundingBox(),item=await sub.getByRole('menuitem',{name:'文件…',exact:true}).boundingBox();
      assert.ok(popup.x>=47&&popup.y>=37&&popup.x+popup.width<=40+width-7&&popup.y+popup.height<=30+height-7,JSON.stringify({width,height,popup}));
      const horizontal=popup.x>=parent.x+parent.width||popup.x+popup.width<=parent.x;
      const start=horizontal?{x:popup.x>parent.x?parent.x+parent.width-1:parent.x+1,y:Math.max(parent.y+1,Math.min(parent.y+parent.height-1,item.y+item.height/2))}:{x:Math.max(parent.x+1,Math.min(parent.x+parent.width-1,item.x+item.width/2)),y:popup.y>parent.y?parent.y+parent.height-1:parent.y+1};
      await page.mouse.move(start.x,start.y);
      await page.mouse.move(item.x+item.width/2,item.y+item.height/2,{steps:12});
      await page.waitForTimeout(220);assert.equal(await sub.isVisible(),true,'Crossing the gap keeps the submenu open');
      await page.mouse.click(item.x+item.width/2,item.y+item.height/2);
      await frame.waitForFunction(()=>operations.some(op=>op[0]==='createEmpty'));
      assert.equal(await frame.evaluate(()=>operations.at(-1)[2]),'/home/dw');
      await frame.evaluate(()=>operations=[]);
    }
    assert.deepEqual([...placements].sort(),['bottom','left','right','top']);
  }finally{await page.close();}
});

test('element menus follow scrolling, pointer menus close on source scrolling, and disposed measurements stay inert',async()=>{
  const page=await fixture();
  try{
    await page.evaluate(async()=>{
      const {attachMenuPosition}=await import('/menu-position.js');window.attach=attachMenuPosition;
      const scroller=document.createElement('div');scroller.id='scroller';scroller.style.cssText='height:180px;overflow:auto;position:fixed;left:20px;top:20px;width:250px';scroller.innerHTML='<div style="height:500px"><button id="anchor" style="margin-top:70px">anchor</button></div>';document.body.append(scroller);
      window.openPosition=(point=false)=>{window.position?.dispose();document.querySelector('#position-menu')?.remove();const menu=document.createElement('div');menu.id='position-menu';menu.className='sd-menu';menu.innerHTML='<div class="sd-menu-list"><button>action</button></div>';menu.style.width='180px';document.body.append(menu);const anchor=document.querySelector('#anchor');window.position=attach(menu,point?{x:130,y:120,contextElement:anchor}:anchor,{onInvalid:()=>menu.remove()});};openPosition();
    });
    await page.locator('#position-menu').waitFor();
    await page.locator('#position-menu').evaluate(async node => { await Promise.all(node.getAnimations().map(a => a.finished.catch(() => {}))); });
    const before=await page.locator('#position-menu').boundingBox();
    await page.locator('#scroller').evaluate(node=>node.scrollTop=20);
    await page.waitForFunction(top=>Math.abs(document.querySelector('#position-menu').getBoundingClientRect().top-top+20)<1,before.y);
    await page.evaluate(()=>openPosition(true));await page.locator('#position-menu').waitFor();
    await page.locator('#scroller').evaluate(node=>node.scrollTop=30);await page.locator('#position-menu').waitFor({state:'detached'});
    await page.evaluate(()=>{openPosition();document.querySelector('#anchor').style.visibility='hidden';});await page.locator('#position-menu').waitFor({state:'detached'});
    assert.equal(await page.evaluate(async()=>{document.querySelector('#anchor').style.visibility='visible';openPosition();const menu=document.querySelector('#position-menu');position.update();position.dispose();const before=menu.getAttribute('style');await new Promise(resolve=>setTimeout(resolve,50));return before===menu.getAttribute('style')&&await position.ready===false;}),true);
    await page.evaluate(()=>{openPosition();document.querySelector('#anchor').remove();});await page.locator('#position-menu').waitFor({state:'detached'});
  }finally{await page.close();}
});

test('component filtering resizes one menu and workspace context replacement closes its original target',async()=>{
  const page=await fixture();
  try{
    await page.addStyleTag({content:fs.readFileSync('src/shell.css','utf8')});
    await page.addStyleTag({content:fs.readFileSync('src/components.css','utf8')});
    await page.evaluate(async()=>{
      const {Components}=await import('/components.ts'),{Workspaces}=await import('/workspaces.ts');
      const anchor=document.createElement('button');anchor.id='anchor';anchor.style.cssText='position:fixed;right:12px;bottom:12px';anchor.textContent='菜单';document.body.append(anchor);
      window.component=Object.create(Components.prototype);component.content=document.querySelector('#chrome');component.showMenu(anchor,Array.from({length:30},(_,i)=>({label:'组件 '+i+' very long label '.repeat(8),action:async()=>{}})),true);
      window.Workspaces=Workspaces;
    });
    const menu=page.locator('.component-menu');await menu.waitFor();const height=(await menu.boundingBox()).height;
    await menu.locator('input').fill('组件 29');await page.waitForFunction(()=>document.querySelector('.component-menu').offsetHeight<150);
    assert.ok((await menu.boundingBox()).height<height);assert.equal(await menu.locator('.component-menu-row:visible').count(),1);
    await page.setViewportSize({width:180,height:160});
    await page.waitForFunction(()=>{const r=document.querySelector('.component-menu').getBoundingClientRect();return r.left>=7&&r.top>=7&&r.right<=innerWidth-7&&r.bottom<=innerHeight-7;});
    await page.evaluate(()=>document.querySelector('#anchor').remove());await menu.waitFor({state:'detached'});
    await page.evaluate(()=>{const anchor=document.createElement('button');document.body.append(anchor);window.workspace=Object.create(Workspaces.prototype);Object.assign(workspace,{components:{hostTabTarget:()=>undefined,cancelSidebarGestures:()=>{}},drag:{cancel:async()=>{}},moving:new Set(),state:{window:{id:'main',activeWorkspace:'one'},workspaces:[{context:{workspaceId:'one'}},{context:{workspaceId:'two'}}]}});workspace.openMenu('one',anchor);workspace.state.window.activeWorkspace='two';workspace.menuPosition.update();});
    await page.locator('.workspace-menu').waitFor({state:'detached'});
  }finally{await page.close();}
});

const directoryMenuFixture=async()=>{
  const page=await fixture();await page.setViewportSize({width:1100,height:720});
  await page.evaluate(async()=>{
    await import('/style.css');await import('/text-menu.js');const {ServerManager}=await import('/servers.ts');
    window.directoryCalls=[];window.directoryNotices=[];window.directoryReadFails=false;
    window.directoryCatalog={schemaVersion:2,revision:1,error:null,canRecover:false,tags:[],proxies:[{id:'P',protocol:'socks5',name:'公司104',host:'192.168.1.104',port:12021,authentication:{type:'none',hasSavedSecret:false,hasSessionSecret:false}}],servers:[{id:'A',protocol:'ssh',name:'目标 A',host:'a.internal',port:22,username:'ops',tagIds:[],route:[{kind:'socks5',proxyId:'P',id:'step'}],authentication:{type:'password',hasSavedSecret:false,hasSessionSecret:false}}]};
    const host=document.querySelector('#chrome');host.innerHTML='<button id="directory-before">之前</button><main id="directory"></main><button id="directory-after">之后</button>';
    window.installTextMenu({read:async()=>'',write:async()=>true,notify:text=>directoryNotices.push(text)});
    window.directoryManager=new ServerManager(host.querySelector('main'),text=>directoryNotices.push(text),{read:async()=>{if(directoryReadFails)throw new Error('目录暂不可用');return structuredClone(directoryCatalog);},change:async()=>{throw new Error('只读交互夹具');}});
    directoryManager.connectionActions={showDisconnection:async context=>directoryCalls.push(['cause',context]),connect:async id=>directoryCalls.push(['connect',id]),cancelAttempt:async id=>directoryCalls.push(['cancel',id]),continueAttempt:async(id,q)=>directoryCalls.push(['continue',id,q]),focusWorkspace:async(id,a)=>directoryCalls.push(['focus',id,a])};
    await directoryManager.start();
  });
  return page;
};
const directoryMenu=page=>page.locator('.catalog-action-menu');
const openDirectoryMenu=async(page,id='P',keyboard=false)=>{
  const row=page.locator(`.connection-node[data-id="${id}"]`);
  if(keyboard){await row.focus();await page.keyboard.press('Shift+F10');}else await row.click({button:'right'});
  await directoryMenu(page).waitFor();return row;
};

test('directory tracks the target separately from an SSH hop and preserves filtered detail and search input',async()=>{
  const page=await directoryMenuFixture();
  try{
    await page.evaluate(async()=>{
      directoryCatalog.servers.push({...directoryCatalog.servers[0],id:'B',name:'Other',host:'b.invalid',
        route:[{kind:'ssh',id:'via',serverId:'A'}]});
      await directoryManager.start();
    });
    const hop=page.locator('.path-node[data-id="A"]'),target=page.locator('.connection-node[data-id="A"]:not(.path-node)');
    const set=state=>page.evaluate(state=>directoryManager.setConnections([{serverId:'A',attemptId:'a1',windowId:'main',
      state,stage:'dns',nodeCount:2,nodeIndex:0,question:null}]),state);
    await hop.click({button:'right'});
    await directoryMenu(page).waitFor();
    await set('connecting');
    assert.equal(await hop.locator('.node-state').textContent(),'路径节点');
    assert.equal(await target.locator('.node-state').textContent(),'连接中');
    assert.equal(await directoryMenu(page).locator('[data-menu-action="delete"]').isDisabled(),true);
    assert.equal(await page.locator('.catalog-object-actions [data-server-action="delete"]').isDisabled(),true);
    assert.equal(await page.locator('.detail-route .route-edge-flow').count(),0);
    await set('connected');
    assert.equal(await target.locator('.good').count(),1);
    assert.equal(await hop.locator('.good').count(),0);
    assert.equal(await directoryMenu(page).locator('[data-menu-action="delete"]').isDisabled(),false);
    await page.keyboard.press('Escape');
    await target.click();
    const search=page.locator('#catalog-query');
    await search.fill('Other');
    assert.equal(await target.count(),0);
    await search.evaluate(input=>{
      input.focus();input.setSelectionRange(1,3);
      input.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true}));
    });
    await set('failed');
    assert.match(await page.locator('.connection-card').innerText(),/连接失败/);
    assert.equal(await hop.locator('.node-state').textContent(),'路径节点');
    assert.deepEqual(await search.evaluate(input=>{
      input.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true}));
      return [document.activeElement===input,input.selectionStart,input.selectionEnd,input.value];
    }),[true,1,3,'Other']);
    await search.fill('');
    assert.equal(await target.locator('.node-state').textContent(),'连接失败');
    await page.locator('.connection-node[data-id="P"] .tree-toggle').click();
    assert.equal(await target.count(),0);
    await set('connected');
    assert.match(await page.locator('.connection-card').innerText(),/前往工作台/);
    await page.locator('.connection-node[data-id="P"] .tree-toggle').click();
    assert.equal(await target.locator('.node-state').textContent(),'已连接');
  }finally{await page.close();}
});

test('directory accepts initial data before first display and cancels delayed narrow-screen selection',async()=>{
  const page=await directoryMenuFixture();
  try{
    await page.setViewportSize({width:700,height:720});
    await page.evaluate(async()=>{
      const host=document.querySelector('#directory');
      const Manager=directoryManager.constructor;
      directoryManager.dispose();
      host.replaceChildren();
      window.directoryManager=new Manager(host,console.warn,{read:async()=>structuredClone(directoryCatalog)});
      directoryManager.setVisible(false);
      directoryManager.setConnections([{serverId:'A',state:'connected'}]);
      await directoryManager.start();
    });
    assert.equal(await page.locator('#directory > *').count(),0);
    await page.evaluate(()=>directoryManager.setVisible(true));
    const row=page.locator('.connection-node[data-id="A"]');
    assert.equal(await row.locator('.node-state').textContent(),'已连接');
    await row.click();
    await page.evaluate(()=>directoryManager.setVisible(false));
    await page.waitForTimeout(550);
    await page.evaluate(()=>directoryManager.setVisible(true));
    assert.equal(await page.locator('.catalog-layout.has-detail').count(),0);
  }finally{await page.close();}
});

test('directory snapshots leave tree geometry, unrelated controls and unchanged menu actions intact',async()=>{
  const page=await directoryMenuFixture();
  try{
    await openDirectoryMenu(page,'A');
    const results=await page.evaluate(async()=>{
      const host=document.querySelector('#directory'),manager=directoryManager;
      const settle=async()=>{await new Promise(requestAnimationFrame);await new Promise(requestAnimationFrame);};
      await settle();
      const path=host.querySelector('.tree-lines path');
      const menu=document.querySelector('.catalog-action-menu');
      const row=host.querySelector('.connection-node[data-id="A"]');
      const changed=[];
      const observer=new MutationObserver(records=>changed.push(...records));
      const observe=node=>observer.observe(node,{subtree:true,childList:true,attributes:true,characterData:true});
      for(const node of host.querySelectorAll('.catalog-toolbar,.path-node,.endpoint-fields,.endpoint-dependencies,.tree-lines'))observe(node);
      let pages=0,lines=0;
      const dom=manager.dom,draw=dom.drawLines.bind(dom),render=dom.render.bind(dom);
      dom.drawLines=()=>{lines++;draw();};
      dom.render=(...args)=>{pages++;render(...args);};
      const view={attemptId:'a1',serverId:'A',windowId:'main',state:'connecting',stage:'dns',nodeIndex:0,nodeCount:2,question:null};
      const other={...view,attemptId:'b1',serverId:'B'};
      manager.setConnections([view,other]);
      await settle();
      const first={text:row.querySelector('.node-state').textContent,title:row.title.endsWith('连接中'),
        menu:!!menu.querySelector('[data-menu-action="cancel-attempt"]'),same:path.isConnected,writes:changed.length};
      observer.disconnect();
      observe(host);observe(menu);
      changed.length=0;
      manager.setConnections([other,{...view,sentBytes:'555'}]);
      manager.setConnections([structuredClone(view)]);
      await settle();
      const redundant=changed.length;
      observer.disconnect();
      observe(menu);
      changed.length=0;
      manager.setConnections([{...view,stage:'sshTunnel'}]);
      await settle();
      const menuWrites=changed.length;
      observer.disconnect();
      manager.setConnections([]);
      const cleared=row.querySelector('.node-state').textContent;
      const counts={pages,lines};
      manager.setVisible(false);
      host.hidden=true;
      manager.setConnections([view]);
      manager.setConnections([]);
      await settle();
      host.hidden=false;
      manager.setVisible(true);
      await settle();
      const keptLayout=path.isConnected;
      row.remove();
      manager.setConnections([{...view,state:'connected'}]);
      const fallback=host.querySelector('.connection-node[data-id="A"] .node-state.good')?.textContent;
      return {first,redundant,menuWrites,cleared,counts,keptLayout,fallback};
    });
    assert.deepEqual(results,{first:{text:'连接中',title:true,menu:true,same:true,writes:0},
      redundant:0,menuWrites:0,cleared:'未连接',counts:{pages:0,lines:0},keptLayout:true,fallback:'已连接'});
  }finally{await page.close();}
});

test('directory suspends drawing while hidden, then restores only current data',async()=>{
  const page=await directoryMenuFixture();
  try{
    await openDirectoryMenu(page,'A');
    const result=await page.evaluate(async()=>{
      const host=document.querySelector('#directory'),manager=directoryManager;
      const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve));
      const active=state=>[{serverId:'A',attemptId:'one',state,windowId:'main',nodeCount:2,nodeIndex:0,stage:'dns',question:null}];
      const read=()=>host.querySelector('.connection-node[data-id="A"] .node-state')?.textContent;
      const original=read();
      manager.setVisible(false);
      const closed=!document.querySelector('.catalog-action-menu');
      const changes=[];
      const observer=new MutationObserver(records=>changes.push(...records));
      observer.observe(host,{subtree:true,childList:true,attributes:true,characterData:true});
      for(let i=0;i<100;i++)manager.setConnections(active(i%2?'connected':'connecting'));
      let ready=0;
      manager.onCatalogReady=()=>ready++;
      directoryCatalog.servers[0].name='Updated';
      directoryCatalog.revision++;
      await manager.start();
      await frame();await frame();
      const hidden={count:changes.length,ready,closed,unchanged:read()===original};
      observer.disconnect();
      manager.setVisible(true);
      const restored=read();
      const heading=host.querySelector('.catalog-detail h2').textContent;
      changes.length=0;
      await frame();await frame();
      observer.observe(host,{subtree:true,childList:true,attributes:true,characterData:true});
      manager.setVisible(true);
      await frame();
      const redundant=changes.length;
      observer.disconnect();
      manager.setVisible(false);
      manager.setConnections(active('failed'));
      manager.setConnections([]);
      manager.setVisible(true);
      const removed=read();
      manager.setVisible(false);
      manager.dispose();
      manager.setVisible(true);
      manager.setConnections(active('connected'));
      await frame();
      return {hidden,restored,heading,redundant,removed,disposed:read()};
    });
    assert.deepEqual(result,{hidden:{count:0,ready:1,closed:true,unchanged:true},restored:'已连接',
      heading:'Updated',redundant:0,removed:'未连接',disposed:'未连接'});
  }finally{await page.close();}
});

test('directory actions never transfer a held click or Space to a replacement attempt or question',async()=>{
  const page=await directoryMenuFixture();
  try{
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.locator('.connection-node[data-id="A"]').click();
    const snapshot=patch=>page.evaluate(patch=>{
      directoryManager.setConnections([{serverId:'A',attemptId:'one',state:'connecting',windowId:'main',
        nodeCount:2,nodeIndex:0,stage:'dns',question:null,...patch}]);
    },patch);
    const question=id=>({kind:'hostKey',id,nodeIndex:0,name:'Gateway',endpoint:'gateway:22'});
    const ended=generation=>({state:'disconnected',lastDisconnection:{summary:'断开',detectedAt:123456,
      context:{workspaceId:'w',serverId:'A',connectionId:'c',generation}}});
    for(const menu of [false,true])for(const space of [false,true]){
      for(const [kind,before,after,expected] of [
        ['cancel-attempt',{},{attemptId:'two'},[]],
        ['continue-attempt',{question:question('q1')},{question:question('q2')},[]],
        ['focus',{state:'connected'},{state:'connected',attemptId:'two'},[]],
        ['cancel-attempt',{},{windowId:'secondary'},[]],
        ['disconnection',ended(1),ended(2),[]],
        ['disconnection',ended(1),{state:'disconnected'},[]],
        ['cancel-attempt',{},{stage:'tcp'},[['cancel','one']]],
      ]){
        await page.evaluate(()=>directoryCalls.length=0);
        await snapshot(before);
        if(menu)await openDirectoryMenu(page,'A');
        const button=menu?directoryMenu(page).locator('[data-menu-action="'+kind+'"]'):
          page.locator('.catalog-detail [data-server-command*="'+kind+'"]');
        if(space){
          await button.focus();
          await page.keyboard.down('Space');
        }else{
          await button.hover();
          await page.mouse.down();
        }
        await snapshot(after);
        if(space)await page.keyboard.up('Space');else await page.mouse.up();
        assert.deepEqual(await page.evaluate(()=>directoryCalls),expected,JSON.stringify({kind,menu,space,after}));
        if(after.attemptId==='two'&&kind==='cancel-attempt'){
          await button.click();
          assert.deepEqual(await page.evaluate(()=>directoryCalls),[['cancel','two']]);
        }
        await page.keyboard.press('Escape');
      }
    }
  }finally{await page.close();}
});

test('directory context menu closes on its source card, arrow and external input without swallowing their actions',async()=>{
  const page=await directoryMenuFixture();
  try{
    let row=await openDirectoryMenu(page);await row.locator('strong').click();await directoryMenu(page).waitFor({state:'detached'});
    assert.equal(await row.getAttribute('aria-selected'),'true');
    row=await openDirectoryMenu(page);const expanded=await row.getAttribute('aria-expanded');await row.locator('.tree-toggle').click();await directoryMenu(page).waitFor({state:'detached'});
    assert.notEqual(await row.getAttribute('aria-expanded'),expanded);await row.locator('.tree-toggle').click();
    await openDirectoryMenu(page);await page.locator('#catalog-query').click();await directoryMenu(page).waitFor({state:'detached'});assert(await page.locator('#catalog-query').evaluate(n=>n===document.activeElement));
    assert.equal(await page.evaluate(()=>directoryManager.menu.source),undefined,'No detached semantic menu source survives dismissal');
    await openDirectoryMenu(page);await page.locator('#directory-after').click();await directoryMenu(page).waitFor({state:'detached'});assert(await page.locator('#directory-after').evaluate(n=>n===document.activeElement));
  }finally{await page.close();}
});

test('directory menu remains cancellable after title clicks and all-disabled refreshes, with native Tab order',async()=>{
  const page=await directoryMenuFixture();
  try{
    const row=await openDirectoryMenu(page);await directoryMenu(page).locator('.catalog-menu-title').click();await page.keyboard.press('Escape');await directoryMenu(page).waitFor({state:'detached'});assert(await row.evaluate(n=>n===document.activeElement));
    await openDirectoryMenu(page);await page.evaluate(async()=>{directoryReadFails=true;await directoryManager.start();});
    assert.equal(await directoryMenu(page).locator('button:not(:disabled)').count(),0);assert(await directoryMenu(page).evaluate(n=>n===document.activeElement));
    await page.keyboard.press('Escape');await directoryMenu(page).waitFor({state:'detached'});
    for(const key of ['Tab','Shift+Tab']){
      await row.focus();await page.keyboard.press(key);const expected=await page.evaluate(()=>document.activeElement.outerHTML);
      await openDirectoryMenu(page,'P',true);assert(await directoryMenu(page).evaluate(n=>n===document.activeElement));await page.keyboard.press(key);await directoryMenu(page).waitFor({state:'detached'});
      assert.equal(await page.evaluate(()=>document.activeElement.outerHTML),expected,key+' follows the source native tab sequence');
    }
    await page.evaluate(async()=>{directoryReadFails=false;await directoryManager.start();});await openDirectoryMenu(page,'A');
    await page.evaluate(()=>directoryManager.setConnections([{serverId:'A',attemptId:'attempt',windowId:'main',state:'connecting',question:null}]));
    await directoryMenu(page).locator('[data-menu-action="cancel-attempt"]').click();assert.deepEqual(await page.evaluate(()=>directoryCalls),[['cancel','attempt']]);
  }finally{await page.close();}
});

test('directory dropdown toggle, command handoff and replacement keep exactly one source and one execution',async()=>{
  const page=await directoryMenuFixture();
  try{
    const trigger=page.locator('#catalog-new-menu');for(const key of ['click','Enter','Space']){
      if(key==='click')await trigger.click();else{await trigger.focus();await page.keyboard.press(key);}await directoryMenu(page).waitFor();
      if(key==='click')await trigger.click();else await page.keyboard.press('Escape');await directoryMenu(page).waitFor({state:'detached'});
    }
    await openDirectoryMenu(page);await openDirectoryMenu(page,'A');assert.equal(await directoryMenu(page).count(),1);
    await directoryMenu(page).locator('[data-menu-action="copy"]').click();await page.locator('dialog[open]').waitFor();assert.equal(await page.evaluate(()=>directoryManager.menu.source),undefined);
    await page.keyboard.press('Escape');await page.locator('dialog[open]').waitFor({state:'detached'});assert(await page.locator('.connection-node[data-id="A"]').evaluate(n=>n===document.activeElement));
    await trigger.click();await directoryMenu(page).locator('[data-menu-action="new-proxy"]').click();await page.locator('dialog[open]').waitFor();await page.keyboard.press('Escape');await page.locator('dialog[open]').waitFor({state:'detached'});assert(await trigger.evaluate(n=>n===document.activeElement));
  }finally{await page.close();}
});

test('directory menu sessions release source scrolling, modal, hidden host and late positioning callbacks',async()=>{
  const page=await directoryMenuFixture();
  try{
    const scrollStyle=await page.addStyleTag({content:'#directory .catalog-list {height:90px;flex:none} #directory .connection-tree {padding-bottom:300px}'});
    for(const keyboard of [false,true]){
      await page.locator('.catalog-list').evaluate(list=>list.scrollTop=0);
      await openDirectoryMenu(page,'P',keyboard);
      await page.locator('.catalog-list').evaluate(list=>list.dispatchEvent(new Event('scroll')));assert.equal(await directoryMenu(page).count(),1,'Unchanged queued scroll is harmless');
      const scroll=await page.locator('.catalog-list').evaluate(list=>{const before=list.scrollTop;list.scrollTop=before>0?0:25;return {before,after:list.scrollTop,height:list.clientHeight,content:list.scrollHeight,overflow:getComputedStyle(list).overflowY,tree:getComputedStyle(list.firstElementChild).paddingBottom};});
      assert.notEqual(scroll.before,scroll.after,JSON.stringify({keyboard,...scroll}));await directoryMenu(page).waitFor({state:'detached'});
      await page.locator('.catalog-list').evaluate(list=>list.scrollTop=0);
    }
    await scrollStyle.evaluate(node=>node.remove());
    await openDirectoryMenu(page);await page.evaluate(()=>document.querySelector('#directory').hidden=true);await directoryMenu(page).waitFor({state:'detached'});assert.equal(await page.evaluate(()=>directoryManager.menu.source),undefined);
    await page.evaluate(()=>document.querySelector('#directory').hidden=false);await openDirectoryMenu(page);await page.evaluate(()=>{const d=document.createElement('dialog');d.id='external-dialog';d.innerHTML='<button>确认</button>';document.body.append(d);d.showModal();d.querySelector('button').focus();});await directoryMenu(page).waitFor({state:'detached'});assert(await page.locator('#external-dialog button').evaluate(n=>n===document.activeElement));await page.locator('#external-dialog').evaluate(n=>n.remove());
    await openDirectoryMenu(page);await page.evaluate(()=>directoryManager.setCloseBlocked(true));await directoryMenu(page).waitFor({state:'detached'});await page.evaluate(()=>directoryManager.setCloseBlocked(false));
    await page.evaluate(async()=>{const row=document.querySelector('.connection-node');for(let i=0;i<8;i++){row.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,clientX:180,clientY:220}));directoryManager.menu.close();}document.querySelector('#directory-after').focus();await new Promise(requestAnimationFrame);});
    assert.equal(await directoryMenu(page).count(),0);assert(await page.locator('#directory-after').evaluate(n=>n===document.activeElement));
    await openDirectoryMenu(page);await page.evaluate(()=>directoryManager.dispose());await directoryMenu(page).waitFor({state:'detached'});await page.evaluate(()=>document.querySelector('.connection-node').dispatchEvent(new MouseEvent('contextmenu',{bubbles:true})));assert.equal(await directoryMenu(page).count(),0);
  }finally{await page.close();}
});


test('directory menu command handoff cannot let old callbacks close a replacement session',async()=>{
  const page=await fixture();
  try{
    await page.evaluate(async()=>{
      const {ServerMenu}=await import('/server-menu.ts');const anchor=document.createElement('button');anchor.id='session-anchor';anchor.textContent='菜单';document.body.append(anchor);
      window.sessionCalls=[];const actions=[{command:{kind:'reload'},label:'刷新',group:'record'}];
      window.sessionMenu=new ServerMenu((command,source)=>{sessionCalls.push({command,source,closed:sessionMenu.source===undefined});openSession({kind:'root'});});
      window.openSession=source=>sessionMenu.show({source,title:source.kind,actions,anchor,reference:anchor,restore:()=>anchor.focus(),valid:()=>true});
      openSession({kind:'toolbar'});
    });
    const menu=directoryMenu(page);await menu.waitFor();await menu.locator('button').click();await menu.waitFor();
    assert.deepEqual(await page.evaluate(()=>sessionCalls),[{command:{kind:'reload'},source:{kind:'toolbar'},closed:true}]);
    assert.equal(await page.evaluate(()=>sessionMenu.source.kind),'root');assert.equal(await menu.count(),1);
    await page.evaluate(()=>new Promise(requestAnimationFrame));assert.equal(await page.evaluate(()=>sessionMenu.source.kind),'root');
    await page.keyboard.press('Escape');await menu.waitFor({state:'detached'});await page.evaluate(()=>sessionMenu.update([]));assert.equal(await page.evaluate(()=>sessionMenu.source),undefined);
    await page.evaluate(()=>{openSession({kind:'toolbar'});sessionMenu.dispose();openSession({kind:'root'});});await page.evaluate(()=>new Promise(requestAnimationFrame));assert.equal(await menu.count(),0);
  }finally{await page.close();}
});

test('directory motion replacement and disposal never accumulate closing projections',async()=>{
  const page=await directoryMenuFixture();
  try{
    const result=await page.evaluate(async()=>{
      const row=document.querySelector('.connection-node[data-id="P"]');
      for(let i=0;i<10;i++){
        row.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,clientX:250+i,clientY:210}));
        await directoryManager.menu.current.position.ready;
      }
      const replaced={live:document.querySelectorAll('.catalog-action-menu').length,ghosts:document.querySelectorAll('[inert][aria-hidden="true"]').length};
      directoryManager.dispose();
      return {replaced,disposed:document.querySelectorAll('.catalog-action-menu,[inert][aria-hidden="true"]').length};
    });
    assert.deepEqual(result,{replaced:{live:1,ghosts:0},disposed:0});
  }finally{await page.close();}
});

test('directory closing tails yield to hidden sources, modal handoff, theme and reduced motion',async()=>{
  const page=await directoryMenuFixture();
  try{
    for(const cause of ['hidden','modal','theme','dispose']){
      await openDirectoryMenu(page);
      const result=await page.evaluate(async cause=>{
        const menu=directoryManager.menu,node=menu.current.node;
        for(const a of node.getAnimations())a.finish();
        menu.close('cancel');
        const ghost=document.querySelector('[inert][aria-hidden="true"]');
        ghost?.getAnimations().forEach(a=>a.pause());
        const hadTail=!!ghost,source=menu.source;
        if(cause==='hidden')document.querySelector('#directory').hidden=true;
        if(cause==='modal'){const d=document.createElement('dialog');d.id='tail-modal';d.innerHTML='<button>确认</button>';document.body.append(d);d.showModal();}
        if(cause==='theme')document.documentElement.dataset.theme='dark';
        if(cause==='dispose')menu.close('immediate');
        await new Promise(requestAnimationFrame);
        return {hadTail,noSource:source===undefined,remaining:document.querySelectorAll('[inert][aria-hidden="true"]').length};
      },cause);
      assert.deepEqual(result,{hadTail:true,noSource:true,remaining:0},cause);
      await page.evaluate(()=>{document.querySelector('#directory').hidden=false;document.querySelector('#tail-modal')?.remove();delete document.documentElement.dataset.theme;});
    }
    await openDirectoryMenu(page);await page.keyboard.press('Escape');await page.emulateMedia({reducedMotion:'reduce'});
    await page.waitForFunction(()=>!document.querySelector('[inert][aria-hidden="true"]'));
    await openDirectoryMenu(page);assert.equal(await directoryMenu(page).evaluate(n=>n.getAnimations().length),0);await page.keyboard.press('Escape');
    assert.equal(await page.locator('[inert][aria-hidden="true"]').count(),0);
  }finally{await page.close();}
});

test('directory entrance uses the real shifted origin and interruption preserves its current picture',async()=>{
  const page=await directoryMenuFixture();
  try{
    const result=await page.evaluate(async()=>{
      const row=document.querySelector('.connection-node[data-id="P"]');
      row.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,clientX:1090,clientY:710}));
      const session=directoryManager.menu.current;await session.position.ready;
      const node=session.node,a=node.getAnimations().find(a=>a.id==='sd-motion:enter');a.pause();a.currentTime=25;
      const before=node.getBoundingClientRect(),opacity=Number(getComputedStyle(node).opacity),origin=getComputedStyle(node).transformOrigin.split(' ').map(Number.parseFloat);
      directoryManager.menu.close('cancel');const ghost=document.querySelector('[inert][aria-hidden="true"]');const after=ghost.getBoundingClientRect();
      return {origin,width:node.offsetWidth||parseFloat(ghost.style.width),before:{x:before.x,y:before.y,width:before.width,height:before.height},after:{x:after.x,y:after.y,width:after.width,height:after.height},opacity,afterOpacity:Number(getComputedStyle(ghost).opacity)};
    });
    assert(result.origin[0]>result.width/2,'Right-edge shift must retain a right-side visual origin');
    for(const key of ['x','y','width','height'])assert(Math.abs(result.before[key]-result.after[key])<.1,`Interrupted ${key} jumps`);
    assert(Math.abs(result.opacity-result.afterOpacity)<.03);
  }finally{await page.close();}
});

test('pure menu geometry is motion-free while the existing positioning entry keeps its standard animation',async()=>{
  const page=await fixture();
  try{
    const result=await page.evaluate(async()=>{
      const {positionMenu,attachMenuPosition}=await import('/menu-position.js');
      const anchor=document.createElement('button');anchor.textContent='来源';document.body.append(anchor);
      const create=()=>{const node=document.createElement('div');node.className='sd-menu';node.innerHTML='<button>操作</button>';document.body.append(node);return node;};
      const pure=create(),positions=[],handle=positionMenu(pure,anchor,{onPosition:p=>positions.push(p)});await handle.ready;
      const geometry={measured:positions.length>0,animations:pure.getAnimations().length};handle.dispose();pure.remove();
      const noProjection=!document.querySelector('[inert][aria-hidden="true"]');
      const standard=create(),legacy=attachMenuPosition(standard,anchor);await legacy.ready;
      const standardEnter=standard.getAnimations().some(a=>a.id==='sd-motion:enter');legacy.dispose();standard.remove();
      return {geometry,noProjection,standardEnter,standardExit:!!document.querySelector('[inert][aria-hidden="true"]')};
    });
    assert.deepEqual(result,{geometry:{measured:true,animations:0},noProjection:true,standardEnter:true,standardExit:true});
  }finally{await page.close();}
});

test('tall directory menus omit scaling and background refreshes do not restart their entrance',async()=>{
  const page=await directoryMenuFixture();
  try{
    await page.evaluate(()=>{directoryCatalog.error='目录读取失败，请检查存储后刷新目录再试。'.repeat(4);});await page.evaluate(()=>directoryManager.start());
    await openDirectoryMenu(page);
    const result=await page.evaluate(async()=>{
      const session=directoryManager.menu.current,node=session.node;
      const a=node.getAnimations().find(a=>a.id==='sd-motion:enter');a.pause();a.currentTime=30;
      const frames=a.effect.getKeyframes(),height=node.offsetHeight;
      directoryManager.setConnections([]);await session.position.update();
      const same=node.getAnimations().includes(a);
      directoryManager.menu.close('tab');const ghost=document.querySelector('[inert][aria-hidden="true"]');
      return {height,firstScale:new DOMMatrixReadOnly(frames[0].transform).a,same,tabTarget:ghost.getAnimations()[0].effect.getKeyframes().at(-1).transform};
    });
    assert(result.height>320,'Disabled reasons exercise the tall-menu path');assert.equal(result.firstScale,1);assert(result.same);assert.equal(result.tabTarget,'none');
  }finally{await page.close();}
});
