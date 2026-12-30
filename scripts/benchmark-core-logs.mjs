// Windows actual WebView2 + isolated logging fixture, no user data or servers.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import net from 'node:net';
import path from 'node:path';
import {spawn,execFileSync} from 'node:child_process';
import {setTimeout as delay} from 'node:timers/promises';
import {chromium} from 'playwright';
import {fixtureBinary} from './cargo-fixture.mjs';

const [binary,mode='full']=process.argv.slice(2);
assert(process.platform==='win32' && binary && fs.statSync(binary).isFile());
assert(['full','quick','rotation'].includes(mode));
const count=mode==='quick'?200:1200;
const stats=values=>{
  const sorted=values.slice().sort((a,b)=>a-b);
  const at=f=>+sorted[Math.ceil(sorted.length*f)-1].toFixed(2);
  return {n:values.length,median:at(.5),p95:at(.95)};
};
const sample=pid=>JSON.parse(execFileSync('powershell.exe',['-NoProfile','-NonInteractive','-Command',
  `Get-CimInstance Win32_Process -Filter "ProcessId=${pid}" | Select-Object ReadTransferCount,UserModeTime,KernelModeTime,PeakWorkingSetSize | ConvertTo-Json -Compress`
],{encoding:'utf8',windowsHide:true}));
async function until(fn,ms=15000){
  const deadline=Date.now()+ms;
  while(!await fn()){assert(Date.now()<deadline,'Native log benchmark timed out');await delay(50);}
}

function prepare(dir,n){
  const logs=path.join(dir,'logs'),writer=path.join(dir,'writer');
  fs.mkdirSync(logs);
  fs.mkdirSync(writer);
  for(let part=0;part<5;part++){
    const rows=[];
    const end=part===4 && mode==='rotation'?100000+28080:(part+1)*n/5;
    for(let i=part*n/5;i<end;i++){
      const row={id:'bench-'+String(i).padStart(6,'0'),receivedAt:1712345600000+i,source:'plugin',
        pluginId:'test.logs',instanceId:'demo',level:i%1000===0?'warn':'info',
        message:'Run message '+String(i).padStart(6,'0'),fields:{tag:'sample'}};
      row.message+='x'.repeat(372-Buffer.byteLength(JSON.stringify(row)));
      rows.push(JSON.stringify(row)+'\n');
    }
    fs.writeFileSync(path.join(logs,(part===4?'current':4-part)+'.jsonl'),rows.join(''));
  }
  const manifest={id:'test.logs',name:'Logging fixture',apiVersion:'2.5',version:'0.1.0',
    target:(process.arch==='arm64'?'aarch64':'x86_64')+'-pc-windows-msvc',entry:'writer.exe'};
  fs.copyFileSync(fixtureBinary('plugin-fixture'),path.join(writer,manifest.entry));
  fs.writeFileSync(path.join(writer,'mode'),'log-benchmark');
  fs.writeFileSync(path.join(writer,'count'),String(count));
  fs.writeFileSync(path.join(writer,'plugin.json'),JSON.stringify(manifest));
  fs.writeFileSync(path.join(dir,'plugins.json'),JSON.stringify([{directory:writer,manifest,enabled:true}]));
  fs.writeFileSync(path.join(dir,'preferences.json'),JSON.stringify({theme:'system',language:'zh-CN',closeBehavior:'exit',backgroundCloseExplained:true}));
  return writer;
}

async function live(page,writer,pid,batch){
  const query=['','live-1-rare-','absent'][batch];
  if(query){
    await page.locator('#log-query').fill(query);
    await page.waitForFunction(()=>!document.querySelector('.log-row'));
    await delay(400);
  }
  await page.evaluate(batch=>{
    window.drawn=[];
    performance.clearResourceTimings();
    performance.setResourceTimingBufferSize(10000);
    window.observer?.disconnect();
    window.observer=new MutationObserver(()=>{
      const msg=document.querySelector('.log-row:last-child .log-select')?.textContent;
      if(msg?.startsWith('live-'+batch+'-')&&window.drawn.at(-1)?.msg!==msg)window.drawn.push({msg,t:Date.now()});
    });
    window.observer.observe(document.getElementById('log-results'),{childList:true,subtree:true,characterData:true});
  },batch);
  const before=sample(pid);
  fs.writeFileSync(path.join(writer,'go-'+batch),'go');
  const done=path.join(writer,'finished-'+batch);
  try{
    await until(()=>fs.existsSync(done),count*60+10000);
  }catch(error){
    const snapshot=await page.evaluate(()=>window.__TAURI_INTERNALS__.invoke('snapshot'));
    const logs=path.resolve(writer,'../logs');
    const stored=fs.readdirSync(logs).flatMap(name=>fs.readFileSync(path.join(logs,name),'utf8')
      .split('\n').filter(line=>line.includes('live-'+batch+'-'))).length;
    throw new Error(`Batch ${batch} stored ${stored}/${count} rows, writer ${snapshot.plugins[0]?.status}`,{cause:error});
  }
  const end='live-'+batch+'-rare-'+(count-1);
  if(batch!==2)await page.waitForFunction(end=>window.drawn.at(-1)?.msg===end,end,{timeout:10000});
  await delay(600);
  const after=sample(pid);
  const {drawn,reads}=await page.evaluate(()=>({
    drawn:window.drawn,
    reads:performance.getEntriesByType('resource').filter(entry=>entry.name.endsWith('/read_logs')).length
  }));
  const waits=JSON.parse(fs.readFileSync(done));
  const logs=path.resolve(writer,'../logs');
  const writes=fs.readdirSync(logs).flatMap(file=>fs.readFileSync(path.join(logs,file),'utf8').split('\n')
    .filter(line=>line.includes('live-'+batch+'-')).map(line=>JSON.parse(line)));
  assert.equal(waits.length,count);
  assert.equal(writes.length,count);
  assert.equal(await page.locator('.log-row').count(),[500,count/10,0][batch]);
  const at=new Map(writes.map(r=>[r.message,r.receivedAt]));
  const times=[...at.values()];
  return {query,count,durationMs:Math.max(...times)-Math.min(...times),ackUs:stats(waits),
    readMiB:(after.ReadTransferCount-before.ReadTransferCount)/1048576,
    cpuMs:(after.UserModeTime-before.UserModeTime+after.KernelModeTime-before.KernelModeTime)/10000,
    peakKiB:after.PeakWorkingSetSize,readRequests:reads||null,updates:drawn.length,
    domLagMs:drawn.length?stats(drawn.map(({msg,t})=>t-at.get(msg))):null,tailMs:batch===2?null:drawn.at(-1).t-at.get(end)};
}

async function measure(n){
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-logs-'));
  let app,browser,page;
  try{
    const writer=prepare(dir,n);
    const socket=net.createServer();
    await new Promise(resolve=>socket.listen(0,'127.0.0.1',resolve));
    const url='http://127.0.0.1:'+socket.address().port;
    const env={...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+socket.address().port,
      WEBVIEW2_USER_DATA_FOLDER:path.join(dir,'wv')};
    await new Promise(resolve=>socket.close(resolve));
    const started=Date.now();
    app=spawn(path.resolve(binary),['--interactive-test','--test-data-dir',dir],{stdio:'ignore',windowsHide:true,env});
    await until(async()=>{
      assert.equal(app.exitCode,null);
      return fetch(url+'/json/version',{signal:AbortSignal.timeout(400)}).then(r=>r.ok,()=>false);
    });
    browser=await chromium.connectOverCDP(url);
    await until(()=>page=browser.contexts().flatMap(c=>c.pages()).find(p=>p.url().includes('tauri.localhost')));
    await page.waitForFunction(async()=>(await window.__TAURI_INTERNALS__.invoke('snapshot')).plugins[0]?.status==='running');
    const snapshot=await page.evaluate(()=>window.__TAURI_INTERNALS__.invoke('snapshot'));
    assert.equal(path.resolve(snapshot.dataDirectory).toLowerCase(),dir.toLowerCase());
    const result={n,mode,version:snapshot.version,target:snapshot.target,readyMs:Date.now()-started};
    for(const [key,filter] of Object.entries({all:{},plugin:{pluginId:'test.logs'},search:{query:'run MESSAGE'},zero:{query:'nonmatching'},rare:{level:'warn'}})){
      const times=await page.evaluate(async({filter,runs})=>{
        const values=[];
        let count;
        for(let i=0;i<=runs;i++){
          const t=performance.now();
          const data=await window.__TAURI_INTERNALS__.invoke('read_logs',{filter});
          values.push(performance.now()-t);
          count=data.length;
        }
        return {first:values.shift(),values,count};
      },{filter,runs:mode==='full'?30:5});
      result[key]={...stats(times.values),first:times.first,count:times.count};
    }
    console.log(JSON.stringify(result));
    if(n===125000){
      const activation=await page.evaluate(async()=>{
        const click=async selector=>{
          const t=performance.now();
          let reading=false;
          const status=()=>document.querySelector('[data-log-part="status"] .activity-read-state')?.textContent;
          const observer=new MutationObserver(()=>{if(status()?.startsWith('正在读取'))reading=true;});
          observer.observe(document.body,{subtree:true,childList:true,characterData:true});
          document.querySelector(selector).click();
          while(!reading||status()!=='实时更新'){
            if(performance.now()-t>10000)throw new Error('Activation timed out');
            await new Promise(requestAnimationFrame);
          }
          observer.disconnect();
          return performance.now()-t;
        };
        const openMs=await click('[data-console-page="logs"]');
        document.querySelector('[data-log-action="pause"]').click();
        await new Promise(resolve=>setTimeout(resolve,250));
        return {openMs,resumeMs:await click('[data-log-action="pause"]')};
      });
      console.log(JSON.stringify(activation));
      await page.locator('.log-row').first().waitFor();
      for(let batch=0;batch<3;batch++)console.log(JSON.stringify(await live(page,writer,app.pid,batch)));
      if(mode==='rotation')assert(fs.readFileSync(path.join(dir,'logs/1.jsonl'),'utf8').includes('live-0-'));
    }
    await page.evaluate(()=>window.__TAURI_INTERNALS__.invoke('plugin:window|close',{label:'main'}));
    await until(()=>app.exitCode!==null);
    assert.equal(app.exitCode,0);
  }finally{
    await browser?.close().catch(()=>{});
    if(app?.exitCode===null){app.kill();await new Promise(resolve=>app.once('exit',resolve));}
    assert.equal(path.dirname(dir),path.resolve(os.tmpdir()));
    assert(path.basename(dir).startsWith('sodeck-logs-'));
    fs.rmSync(dir,{recursive:true,force:true,maxRetries:8,retryDelay:200});
  }
}
for(const n of mode==='full'?[500,25000,125000]:[125000])await measure(n);
