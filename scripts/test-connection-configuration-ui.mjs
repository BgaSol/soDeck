import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import net from 'node:net';
import readline from 'node:readline';
import {spawn,spawnSync} from 'node:child_process';
import {createServer} from 'vite';
import {chromium} from 'playwright';
import {fixtureBinary} from './cargo-fixture.mjs';
import {forwardCloseEvent} from './fixtures/events.js';

const build=spawnSync('cargo',['build','--manifest-path','src-tauri/Cargo.toml','--features','test-fixtures','--bin','catalog-fixture','--locked'],{stdio:'inherit',windowsHide:true});
assert.equal(build.status,0);
const directory=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-config-ui-'));
const child=spawn(fixtureBinary('catalog-fixture'),[directory],{stdio:['pipe','pipe','inherit'],windowsHide:true,env:{...process.env,SODECK_TEST_CLOSE_EVENTS:'1',SODECK_TEST_DESKTOP_CATALOG:'1'}}),queue=[];
let page;
readline.createInterface({input:child.stdout}).on('line',line=>{
  const response=JSON.parse(line);
  if(forwardCloseEvent(response,page?[page]:[]))return;
  const request=queue.shift();
  if(typeof response.error==='object')request.resolve({desktopError:response.error});
  else if(response.error)request.reject(new Error(response.error));
  else request.resolve(response.value);
});
const call=(command,args={})=>new Promise((resolve,reject)=>{queue.push({resolve,reject});child.stdin.write(JSON.stringify({command,args})+'\n');});
child.on('exit',()=>{for(const request of queue.splice(0))request.reject(new Error('Core fixture exited'));});
const sockets=new Set(),listeners=[];
async function endpoint(){const listener=net.createServer(socket=>{sockets.add(socket);socket.on('data',()=>{});socket.on('error',()=>{});socket.on('close',()=>sockets.delete(socket));});await new Promise(resolve=>listener.listen(0,'127.0.0.1',resolve));listeners.push(listener);return listener.address().port;}
const original=await endpoint(),replacement=await endpoint();
const vite=await createServer({server:{host:'127.0.0.1',port:0}});await vite.listen();const url=vite.resolvedUrls.local[0];
const browser=await chromium.launch({headless:true});page=await browser.newPage({viewport:{width:1100,height:720}});const errors=[];
page.on('pageerror',error=>errors.push(String(error)));
let lostReply=true,applyCalls=0,requestReads=0,failRead=true;
await page.exposeBinding('testInvoke',async(_,command,args)=>{
  if(command==='server_catalog'&&applyCalls&&failRead)throw new Error('simulated catalog read failure');
  if(command==='apply_connection_configuration'){applyCalls++;const result=await call(command,args);if(lostReply){lostReply=false;throw new Error('simulated lost accepted response');}return result;}
  if(command==='connection_configuration_request')requestReads++;
  return call(command,args);
});
await page.route(url+'__fixture_events.js',route=>route.fulfill({contentType:'text/javascript',body:fs.readFileSync('scripts/fixtures/events.js')}));
await page.route(url,route=>route.fulfill({contentType:'text/html',body:`<html lang="zh-CN"><head><meta charset="utf-8"></head><body><main></main><script type="module">
import {acceptLocale} from '/localization.ts';import '/style.css';import {ServerManager} from '/servers.ts';import {ConnectionsUi} from '/connections.ts';import {CloseCoordinator} from '/close.ts';
import {installFixtureEvents} from '/__fixture_events.js';
window.__TAURI_INTERNALS__={};window.adapter=async(cmd,args)=>{const result=await window.testInvoke(cmd,args);if(result?.desktopError)throw result.desktopError;return result;};installFixtureEvents();
acceptLocale({preference:'zh-CN',language:'zh-CN',revision:'1'});window.notices=[];const notify=text=>notices.push(text);
window.manager=new ServerManager(document.querySelector('main'),notify);window.connections=new ConnectionsUi('main',views=>manager.setConnections(views),notify);manager.connectionActions=connections;
window.closer=new CloseCoordinator(window.adapter,()=> 'main',async()=>[],()=>{},notify);manager.observeConfiguration=closer.observeConfiguration;await closer.start();await manager.start();window.refreshConnections=setInterval(()=>void connections.refresh(),100);window.testReady=true;
</script></body></html>`}));
try{
  const saved=await call('change_catalog',{revision:0,change:{op:'saveServer',draft:{name:'配置切换测试',host:'127.0.0.1',port:original,username:'ops',authentication:{type:'password',secret:{action:'replace',value:'private-ui-marker',remember:true}},route:[]}}});
  const server=saved.selectedId;
  await call('connection',{command:{op:'start',serverId:server}});
  await page.goto(url);await page.waitForFunction(()=>window.testReady);
  await page.locator(`.connection-node[data-id="${server}"]`).click();
  await page.locator('.catalog-detail [data-server-action="edit"]').click();
  const form=page.locator('dialog form');await form.locator('[data-field="port"]').fill(String(replacement));
  const save=form.getByRole('button',{name:'保存并重新连接',exact:true});await save.waitFor();
  await save.click();await form.waitFor({state:'hidden',timeout:5000});
  await page.locator('.catalog-page > .error-box').filter({hasText:/配置已保存/}).waitFor({timeout:5000});
  assert.deepEqual(await page.evaluate(()=>manager.closeInputs('collect')),[]);
  failRead=false;
  await page.locator('.catalog-page [data-server-action="reload"]').first().click();
  await page.locator('.catalog-page > .error-box').waitFor({state:'hidden'});
  await page.waitForFunction(()=>window.notices.some(message=>message.includes('配置已保存')));
  assert.equal(applyCalls,1,'Lost accepted responses must be recovered by querying the original request');assert(requestReads>0);
  const catalog=await call('server_catalog');assert.equal(catalog.servers[0].port,replacement);
  const views=await call('connection',{command:{op:'snapshot'}});assert.equal(views[0].endpoint,`127.0.0.1:${replacement}`);assert(views[0].configurationOperationId);
  assert.equal((await call('workspace_snapshot',{window:'main'})).workspaces.length,0,'An unfinished SSH handshake cannot create a workspace');
  const progress=page.getByLabel('连接配置生效进度',{exact:true});await progress.waitFor();
  await progress.getByRole('button',{name:'取消未完成重连',exact:true}).click();await progress.waitFor({state:'hidden'});
  assert.equal((await call('server_catalog')).servers[0].port,replacement,'Cancelling reconnection does not roll back the saved endpoint');
  await page.waitForFunction(()=>document.querySelector('.connection-card')?.textContent.includes('已取消'));

  // Lose an ordinary write reply after the real directory has changed.
  await page.evaluate(()=>{
    const original=window.adapter;
    window.plainWrites=0;
    window.adapter=async(command,args)=>{
      const result=await original(command,args);
      if(command==='change_catalog'){
        window.plainWrites++;
        throw new Error('lost catalog reply');
      }
      return result;
    };
  });
  const edit=page.locator('.catalog-detail [data-server-action="edit"]');
  await edit.click();
  await form.locator('[data-field="name"]').fill('普通保存回执检查');
  await form.locator('[type="submit"]').click();
  const comparison=form.locator('[data-dom-key="save-result"]');
  await comparison.filter({hasText:'普通保存回执检查'}).waitFor();
  assert.equal(await form.locator('[type="submit"]').count(),0);
  assert.equal(await form.locator('[data-field="name"]').isDisabled(),true);
  await form.locator('[data-server-action="compare-catalog"]').click();
  assert.equal(await page.evaluate(()=>plainWrites),1);
  await page.keyboard.press('Escape');
  await page.locator('[data-server-action="confirm-no"]').click();
  await comparison.waitFor();
  await page.evaluate(()=>manager.closeInputs('discard'));

  // The fixture has no such receipt. Exercise the production error code
  // through real close_status, without a minute-long sleep in the UI suite.
  await call('connection',{command:{op:'start',serverId:server}});
  await page.evaluate(async()=>{
    await connections.refresh();
    const original=window.adapter;
    window.attempts=[];
    window.recoveryReads=0;
    window.adapter=async(command,args)=>{
      if(command==='apply_connection_configuration'){
        attempts.push(args.requestId);
        if(attempts.length===1)throw {kind:'rejected',message:'业务拒绝'};
        if(attempts.length===2)return {state:'accepted',operation:{
          id:'expired-test',phase:'preparing',revision:1,window:'main',inputs:{main:{}},views:[],workspaces:[],
          inputRound:1,decisionRevision:1,dirty:[],target:{kind:'connections',ids:[]},
          configurationApply:{saved:false,targets:args.targets,selectedId:null}
        }};
        throw new Error('no reply');
      }
      if(command==='connection_configuration_request')recoveryReads++;
      return original(command,args);
    };
  });
  async function changePort(){
    await edit.click();
    await form.locator('[data-field="port"]').fill(String(original));
    await save.waitFor({timeout:5000});
  }
  await changePort();
  await save.click();
  await form.locator('.error-box').filter({hasText:'业务拒绝'}).waitFor();
  await save.click();
  await comparison.filter({hasText:'暂时无法确认'}).waitFor({timeout:6000});
  assert.equal(await form.locator('[data-server-action="check-save"]').count(),0);
  assert.equal(await form.locator('[data-field="port"]').inputValue(),String(original));
  assert.deepEqual(await page.evaluate(async()=> (await manager.closeInputs('collect')).map(d=>[d.dirty,d.busy])),[[true,false]]);
  await page.evaluate(()=>manager.closeInputs('discard'));
  await changePort();
  await save.click();
  await comparison.waitFor({timeout:5000});
  assert.equal(await page.evaluate(()=>recoveryReads),2);
  await form.locator('[data-server-action="check-save"]').click();
  await page.waitForFunction(()=>recoveryReads===3);
  assert.equal(await page.evaluate(()=>new Set(attempts).size),3);
  await form.locator('footer [data-server-action="cancel"]').click();
  await page.locator('[data-server-action="confirm-yes"]').click();
  await form.waitFor({state:'hidden'});
  assert.equal((await call('server_catalog')).servers[0].port,replacement);
  assert.deepEqual(errors,[]);
  assert(!(await page.locator('body').innerText()).includes('private-ui-marker'));
  console.log('Connection configuration UI: core impact preview, explicit save/reconnect, old attempt replacement, lost-response recovery without resubmission, nonmodal progress, cancellation without rollback, unknown and expired receipts, explicit rejection, catalog read failure, and secret redaction passed.');
}finally{
  await page.evaluate(()=>{clearInterval(window.refreshConnections);window.closer?.dispose();window.connections?.dispose();window.manager?.dispose();}).catch(()=>{});
  await browser.close();await vite.close();for(const socket of sockets)socket.destroy();for(const listener of listeners)await new Promise(resolve=>listener.close(resolve));
  if(child.exitCode===null){const exited=new Promise(resolve=>child.once('exit',resolve));child.stdin.end();await exited;}
  assert.equal(path.dirname(directory),os.tmpdir());assert(path.basename(directory).startsWith('sodeck-config-ui-'));fs.rmSync(directory,{recursive:true,force:true});
}
