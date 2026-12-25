// Actual terminal UI with controlled font, startup receipt and output ordering.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createServer} from 'vite';
import {chromium} from 'playwright';
assert.equal(spawnSync(process.execPath,['build.mjs'],{cwd:'plugins/terminal',stdio:'inherit',windowsHide:true}).status,0);
const vite=await createServer({server:{host:'127.0.0.1',port:0}});await vite.listen();const url=vite.resolvedUrls.local[0];
const browser=await chromium.launch({headless:true});
try{
  if(process.env.SODECK_TEST_ZSH_CAPTURE){
    const capture=JSON.parse(fs.readFileSync(process.env.SODECK_TEST_ZSH_CAPTURE,'utf8'));
    const page=await browser.newPage();await page.setContent('<!doctype html>');
    await page.addScriptTag({path:path.resolve('plugins/terminal/node_modules/@xterm/xterm/lib/xterm.js')});
    const results=await page.evaluate(async samples=>{
      const results=[];
      for(const sample of samples){
        const terminal=new Terminal({cols:sample.cols,rows:sample.rows});
        await new Promise(resolve=>terminal.write(Uint8Array.from(atob(sample.dataBase64),c=>c.charCodeAt(0)),resolve));
        results.push({row:terminal.buffer.active.cursorY,first:terminal.buffer.active.getLine(0).translateToString(true)});terminal.dispose();
      }
      // The old 80-column PTY output must reproduce the original residual marker at 60 columns.
      const terminal=new Terminal({cols:60,rows:24}),old=samples.find(s=>s.cols===80);
      await new Promise(resolve=>terminal.write(Uint8Array.from(atob(old.dataBase64),c=>c.charCodeAt(0)),resolve));
      results.push({residual:terminal.buffer.active.getLine(0).translateToString(true).trim()});terminal.dispose();
      return results;
    },capture.samples);
    assert.deepEqual(results.slice(0,3),Array.from({length:3},()=>({row:0,first:'custom> '})));
    assert.equal(results[3].residual,'%');await page.close();
    console.log(`Actual ${capture.system} ${capture.zsh}: matched dimensions clean; old mismatch reproduced.`);
  }
  for(const scenario of ['cold-font','font-failure','hidden','candidate','candidate-opening','lost-receipt','silent','restore','restore-latest-size','history','pending','offline-opening']){
    const page=await browser.newPage({viewport:{width:640,height:650}}),errors=[];
    page.on('pageerror',e=>errors.push(String(e)));page.setDefaultTimeout(8000);
    let releaseFont;
    const fontGate=new Promise(resolve=>releaseFont=resolve);
    await page.route(url+'__terminal__/**',async route=>{
      const relative=new URL(route.request().url()).pathname.replace('/__terminal__/','');
      if(scenario==='cold-font'&&relative.startsWith('fonts/'))await fontGate;
      if(scenario==='font-failure'&&relative.startsWith('fonts/'))return route.abort();
      let body=fs.readFileSync(path.join('plugins/terminal/ui',relative));
      if(relative==='vendor/xterm.js')body=Buffer.concat([body,Buffer.from('\n;const RealTerminal=Terminal;window.Terminal=class extends RealTerminal{constructor(o){super(o);window.testTerminal=this;}};')]);
      return route.fulfill({contentType:{'.html':'text/html','.js':'text/javascript','.css':'text/css','.woff2':'font/woff2'}[path.extname(relative)]||'application/octet-stream',body});
    });
    await page.route(url,route=>route.fulfill({contentType:'text/html',body:`<!doctype html><style>html,body,iframe{width:100%;height:100%;border:0;margin:0}</style><iframe></iframe><script>
      const scenario=${JSON.stringify(scenario)},iframe=document.querySelector('iframe'),post=m=>iframe.contentWindow.postMessage({channel:'sodeck-ui-v2',surfaceId:'startup-ui',...m},location.origin);
      let packet=0,offset=0,cols=scenario==='restore-latest-size'?60:80,rows=24,opened=scenario.startsWith('restore')||scenario==='history',first=true;window.starts=[];window.resizes=[];window.reads=0;window.created=[];
      const initialCols=cols;
      window.checks=0;window.saved=0;
      window.saveHistory=()=>post({type:'flush',id:'save-history',freeze:false});
      window.connection=(connected,connectionEnded=false)=>post({type:'connectionChanged',connected,connectionEnded,workspaceConnected:connected||connectionEnded});
      const state=()=>({startup:{state:opened?'opened':scenario.endsWith('-opening')?'opening':'waitingSize'},streamId:opened?'pty':null,initialSize:opened?{cols:scenario.startsWith('restore')?initialCols:cols,rows}:null,integration:{mode:'off'},createParams:['history','pending'].includes(scenario)?{launch:{kind:'command',command:'must-not-replay'}}:{}});
      const send=(kind,data=[],metadata)=>post({type:'data',data:{kind,data,metadata,packet:++packet,offset:offset+=data.length}});
      window.show=()=>post({type:'visibilityChanged',visible:true});window.own=()=>post({type:'surfaceReady'});
      window.sourceOpened=()=>{cols=61;opened=true;};
      window.changeSettings=()=>post({type:'settingsChanged',settings:{pageId:'appearance',definitionToken:'test',revision:'1',values:{font:{source:'preset',id:'source-code-pro'},fontSize:18}}});
      addEventListener('message',e=>{const m=e.data,p=m.params;if(e.source!==iframe.contentWindow||m.channel!=='sodeck-ui-v2')return;
        if(m.type==='ready'){post({type:'mount',locale:{preference:'zh-CN',language:'zh-CN',revision:'1'},visible:scenario!=='hidden',readOnly:scenario.startsWith('candidate'),connected:!['history','offline-opening'].includes(scenario),connectionEnded:scenario==='history',workspaceConnected:scenario==='history',context:{generation:1},data:state()});return;}
        if(m.type==='prepared'){window.prepared=true;if(!scenario.startsWith('candidate'))window.own();return;}
        if(m.type==='flushed'){window.flushed=m;return;}
        if(m.type!=='request')return;let data={};
        if(m.method==='read'){window.reads++;data=state();}
        if(m.method==='event'&&p.action==='createTerminal'){window.created.push(p);data={status:scenario==='pending'&&window.created.length===1?'pending':'completed'};}
        if(m.method==='event'&&p.action==='terminalCommandStatus'){
          window.checks++;
          window.releaseStatus=()=>post({type:'response',id:m.id,data:{status:'pending'}});
          return;
        }
        if(m.method==='event'&&p.action==='startTerminal'){
          window.starts.push(p);cols=p.cols;rows=p.rows;opened=true;data=state();
          if(scenario==='lost-receipt'&&first){first=false;post({type:'response',id:m.id,error:{code:'requestTimeout',message:'lost receipt',data:{dispatch:'unknown'}}});return;}
        }
        if(m.method==='data'){
          if(p.op==='resize')window.resizes.push(p);
          if(p.op==='checkpoint'&&p.done)window.saved++;
          if(p.op==='attach'){
            if(scenario==='restore-latest-size')cols=80;
            send('reset',[],scenario==='restore-latest-size'?{cols,rows}:undefined);send('restore');
            if(scenario!=='silent'){
              // zsh PROMPT_SP: marker + (columns - 1) spaces + CR/erase + prompt.
              const text='\u001b[1m\u001b[7m%\u001b[27m\u001b[0m'+' '.repeat(cols-1)+'\\r \\r\\u001b[Jmac> ';
              send('data',Array.from(new TextEncoder().encode(text)));
            }
            send('caughtUp');
            if(['history','pending'].includes(scenario))send('end');
          }
        }
        post({type:'response',id:m.id,data});
      });iframe.src='/__terminal__/index.html';</script>`}));
    await page.goto(url);await page.waitForFunction(()=>window.prepared);
    if(['cold-font','hidden','candidate'].includes(scenario)){
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      assert.equal(await page.evaluate(()=>window.starts.length),0,scenario+' cannot start early');
      if(scenario==='cold-font'){await page.evaluate(()=>window.changeSettings());releaseFont();}
      if(scenario==='hidden')await page.evaluate(()=>window.show());
      if(scenario==='candidate')await page.evaluate(()=>window.own());
    }
    if(scenario==='candidate-opening'){
      await page.waitForTimeout(350);
      assert.equal(await page.evaluate(()=>window.reads),0,'Read-only candidates do not probe startup');
      await page.evaluate(()=>{window.sourceOpened();window.own();});
    }
    if(scenario==='offline-opening'){
      await page.waitForTimeout(400);
      assert.equal(await page.evaluate(()=>window.reads),0);
      await page.evaluate(()=>{window.sourceOpened();window.connection(true);});
    }
    const child=()=>page.frames().find(f=>f.url().includes('/__terminal__/'));
    await child().waitForFunction(()=>document.body.dataset.ready==='true');
    const result=await child().evaluate(()=>({cols:testTerminal.cols,row:testTerminal.buffer.active.cursorY,first:testTerminal.buffer.active.getLine(0).translateToString(true)}));
    assert.equal(result.row,0,scenario+' prompt stays on first line');
    assert.equal(result.first,scenario==='silent'?'':'mac> ',scenario+' preserves zsh bytes without residual marker');
    const starts=await page.evaluate(()=>window.starts);
    assert.equal(starts.length,['restore','restore-latest-size','candidate-opening','offline-opening','history'].includes(scenario)?0:1,scenario+' starts once');
    if(starts.length)assert.equal(starts[0].cols,result.cols);
    if(!scenario.startsWith('restore')&&!scenario.endsWith('-opening'))assert.deepEqual(await page.evaluate(()=>window.resizes),[],scenario+' startup requires no corrective resize');
    if(scenario==='restore-latest-size'){
      await page.waitForFunction(()=>window.resizes.length>0);
      const fitted=await child().evaluate(()=>testTerminal.cols);
      assert.equal((await page.evaluate(()=>window.resizes.at(-1))).cols,fitted);
    }
    if(scenario==='lost-receipt')assert(await page.evaluate(()=>window.reads>0));
    if(scenario==='pending'){
      await child().getByRole('button',{name:'重新打开终端',exact:true}).click();
      await child().locator('#status').filter({hasText:'终端请求待确认'}).waitFor();
      await page.evaluate(()=>window.connection(false));
      await page.waitForTimeout(1150);
      assert.equal(await page.evaluate(()=>window.checks),0,'a disconnected terminal must not poll pending commands');
      await page.evaluate(()=>window.connection(true));
      await page.waitForFunction(()=>window.releaseStatus);
      assert.equal(await page.evaluate(()=>window.created.length),1,'reconnect only checks the original command');
      await page.evaluate(()=>{window.connection(false,true);window.releaseStatus();});
      await child().getByRole('button',{name:'新建终端',exact:true}).click();
      await page.waitForFunction(()=>window.created.length===2);
      assert.deepEqual(await page.evaluate(()=>window.created[1].params),{});
      await page.waitForTimeout(1150);
      assert.equal(await page.evaluate(()=>window.checks),1,'an old pending result cannot restart the timer');
    }
    if(scenario==='history'){
      await page.evaluate(()=>window.saveHistory());
      await page.waitForFunction(()=>window.flushed);
      assert.equal(await page.evaluate(()=>window.flushed.error),undefined);
      assert.equal(await page.evaluate(()=>window.saved),1,'a history view can save its own terminal after disconnect');
      await child().getByRole('button',{name:'新建终端',exact:true}).click();
      await page.waitForFunction(()=>window.created.length===1);
      assert.deepEqual((await page.evaluate(()=>window.created[0])).params,{},'A history page creates a fresh terminal without replaying its original command');
      await child().getByRole('button',{name:'新建终端',exact:true}).click();
      await page.waitForFunction(()=>window.created.length===2);
    }
    assert.deepEqual(errors,[]);releaseFont();await page.close();
    console.log('Terminal startup passed: '+scenario);
  }
}finally{await browser.close();await vite.close();}
