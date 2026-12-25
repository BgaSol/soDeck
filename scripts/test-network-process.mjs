import {blockTarget,restoreTarget} from './write-failure-fixture.mjs';
import {verifyNetworkCommands} from './test-network-commands.mjs';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import net from 'node:net';
import {pluginPeer,until} from './docker-process.mjs';
import '../plugins/network-proxy/tests/localization-process.mjs';
const executable=process.env.SODECK_TEST_NETWORK_EXECUTABLE;
if(!executable)throw new Error('Set SODECK_TEST_NETWORK_EXECUTABLE to the native network plugin executable');
const directory=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-network-process-'));
const context={workspaceId:'network-test',serverId:'server',connectionId:'connection',generation:1};
const changes=[];let pathInfo,listener,createCount=0,pollCount=0,failQuery=false,allowCleanup=false,stopped=false,holdQuery,enteredQuery,failRelease=true;
const observed=()=>({state:'observed',listenerId:'listener',cleanupComplete:stopped,snapshot:{listenerId:'listener',path:pathInfo,state:stopped?'closed':'running',cleanupComplete:stopped,address:listener?.address()&&{host:'127.0.0.1',port:listener.address().port}}});
const peer=pluginPeer(executable,async(method,p)=>{
  if(method==='logging.write'||method==='messages.publish')return {};
  if(method==='state.put')return {revision:'1'};
  if(method==='state.get')return {record:{revision:'0',present:false}};
  if(method==='state.remove')return {};
  if(method==='ui.changed'){changes.push(p);return {accepted:true,revision:p.revision};}
  if(method==='net.poll'){pollCount++;return {items:[]};}
  if(method==='net.listener.create'){
    createCount++;assert.equal(createCount,1,'Lost create response must never cause a second listener');listener=net.createServer();await new Promise(resolve=>listener.listen(0,'127.0.0.1',resolve));throw Object.assign(new Error('Create accepted; reply lost'),{code:-32003,data:{dispatch:'unknown'}});
  }
  if(method==='net.listener.lookup'){
    if(holdQuery){enteredQuery?.();await holdQuery;}
    if(failQuery)throw Object.assign(new Error('Query reply lost'),{code:-32003,data:{dispatch:'unknown'}});
    return observed();
  }
  if(method==='net.listener.cancel'){
    if(allowCleanup&&!stopped){await new Promise(resolve=>listener.close(resolve));stopped=true;}
    return observed();
  }
  if(method==='net.listener.release'){if(failRelease)throw Object.assign(new Error('Release reply lost'),{code:-32003,data:{dispatch:'unknown'}});return {released:true};}
  throw new Error('Unexpected call: '+method);
});
const request=(method,viewId,extra={})=>peer.request(method,{viewId,context,...extra});
const event=(data)=>request('ui.event','manager',{data});
const read=(args={},view='manager')=>request('ui.getView',view,{viewType:'manager',data:{read:{action:'snapshot',...args},observe:true}}).then(r=>{assert.equal(r.metadata,undefined);return r.data;});
const row=()=>read().then(r=>r.catalog.rules[0]);
try{
  await peer.initialize({dataDirectory:directory,});
  await request('ui.createView','manager',{viewType:'manager'});
  await new Promise(resolve=>setTimeout(resolve,250));assert.equal(pollCount,0,'An idle manager must not poll');
  await assert.rejects(peer.request('ui.getView',{viewId:'manager',viewType:'manager',context:{...context,generation:2},data:{read:{action:'snapshot'}}}),/视图或连接已更换|staleContext/);
  await assert.rejects(peer.request('ui.getView',{viewId:'manager',viewType:'manager',context,data:{read:{action:'snapshot',knownRevision:1,unexpected:true}}}),/无效|invalid/);
  const root=await read();
  assert.equal((await read({knownRevision:root.revision})).unchanged,true);
  await request('ui.createView','sibling',{viewType:'manager'});
  await read({},'sibling');
  const rule={id:'rule',serverId:'server',name:'test',revision:0,type:'socks5',bind:{host:'127.0.0.1',port:0}};
  const edit=await event({action:'edit.begin',rule});
  await until(async()=>changes.length,Boolean);
  assert.deepEqual(changes.map(p=>p.viewId),['manager']);
  const draft=await event({action:'draft',rule,draftRevision:edit.data.draftRevision});
  const committed=await event({action:'save',requestId:'save-test',draftRevision:draft.data.draftRevision});
  assert.deepEqual(committed.data.saveReceipt,{state:'committed',requestId:'save-test',draftRevision:draft.data.draftRevision,ruleId:'rule',ruleRevision:1});
  await until(async()=>changes.some(p=>p.viewId==='sibling'),Boolean);
  await request('ui.disposeView','sibling');
  await assert.rejects(read({},'sibling'),/视图或连接已更换|staleContext/);
  assert.equal(createCount,0,'Saving a rule must not start a listener');
  await event({action:'start',id:'rule'});
  await until(row,r=>r.run?.snapshot.state==='running');
  const port=listener.address().port;
  const pathDetail='主机\\路径'.repeat(2450);
  pathInfo=pathDetail;
  const first=await until(read,s=>typeof s.part==='string');
  pathInfo=undefined;
  const frozen=first.revision;
  let joined=first.part,cursor=first.next;
  await until(async()=>changes.some(p=>p.viewId==='manager'&&BigInt(p.revision)>BigInt(frozen)),Boolean);
  while(cursor){
    const page=await read({cursor});assert.equal(page.revision,frozen);
    assert(Buffer.byteLength(JSON.stringify(page))<=24*1024);joined+=page.part;cursor=page.next;
  }
  assert.equal(JSON.parse(joined).catalog.rules[0].run.snapshot.path,pathDetail);
  const current=await read();assert(BigInt(current.revision)>BigInt(frozen));assert(!current.part);
  failQuery=true;await until(row,r=>Boolean(r.run?.queryError));
  await assert.rejects(event({action:'start',id:'rule'}),/清理|确认/);
  await assert.rejects(event({action:'delete',id:'rule',revision:1}),/清理|确认/);
  assert.equal(createCount,1);assert(listener.listening);
  failQuery=false;
  let releaseQuery;holdQuery=new Promise(resolve=>releaseQuery=resolve);
  const entered=new Promise(resolve=>enteredQuery=resolve);await entered;
  await event({action:'stop',id:'rule'}); // Must return even while the background RPC is blocked.
  releaseQuery();holdQuery=null;
  await until(row,r=>r.run?.stopRequested&&!r.run.queryError);
  await assert.rejects(event({action:'delete',id:'rule',revision:1}),/清理|确认/);
  assert(listener.listening,'Stop ACK must not be treated as complete cleanup');
  allowCleanup=true;await until(row,r=>r.run?.snapshot.cleanupComplete&&r.run.queryError);
  await assert.rejects(event({action:'start',id:'rule'}),/清理|确认/);
  await assert.rejects(event({action:'delete',id:'rule',revision:1}),/清理|确认/);
  failRelease=false;await until(row,r=>r.run?.canStart===true);
  assert(pollCount>0,'The first client must be accepted while listening');
  const stoppedAt=pollCount;await new Promise(resolve=>setTimeout(resolve,250));
  assert.equal(pollCount,stoppedAt,'Released history must not poll');
  const replacement=net.createServer();await new Promise(resolve=>replacement.listen(port,'127.0.0.1',resolve));await new Promise(resolve=>replacement.close(resolve));
  const blockedWrite=path.join(directory,'network-rules.json');blockTarget(blockedWrite);
  await assert.rejects(event({action:'delete',id:'rule',revision:1}),/保存失败/);
  assert.equal((await row()).run.canStart,true,'Failed deletion must preserve the stopped run');assert.equal(createCount,1);
  restoreTarget(blockedWrite);
  await event({action:'delete',id:'rule',revision:1});assert.equal(createCount,1);
  console.log('Network process: query failure, unlocked stop, explicit save/start/delete, and actual port cleanup passed.');
  await peer.close();
}finally{
  if(holdQuery)holdQuery=null;
  if(listener?.listening)await new Promise(resolve=>listener.close(resolve));
  if(peer.child.exitCode===null){peer.child.kill();await new Promise(resolve=>peer.child.once('exit',resolve));}
  assert.equal(path.dirname(directory),os.tmpdir());assert(path.basename(directory).startsWith('sodeck-network-process-'));fs.rmSync(directory,{recursive:true,force:true});
}

await verifyNetworkCommands(executable);
