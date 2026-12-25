import {blockTarget,restoreTarget} from './write-failure-fixture.mjs';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import net from 'node:net';
import {pluginPeer} from './plugin-peer.mjs';
import {until} from './docker-process.mjs';

export async function verifyNetworkCommands(executable,{requireGrouped=false}={}){
  const directory=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-network-commands-'));
  const context={workspaceId:'commands',serverId:'server',connectionId:'connected',generation:1};
  let failService=true,failedAt=0,serviceRetry=0,lostRemove=false,removeChecked=false;
  const records=new Map(),listeners=new Map(),probes=new Map();let selectionMode='success',holdCleanup=false,unexpectedOpens=0;const rejectedPeers=new Set();let creates=0,lostPut=false,loseCreate=true,failLookup=false;
  const key=p=>JSON.stringify([p.viewId,p.expectedContext,p.topic,p.key]);
  const snapshot=entry=>({state:'observed',listenerId:entry.id,cleanupComplete:entry.closed,snapshot:{state:entry.closed?'closed':'running',cleanupComplete:entry.closed,address:entry.address,clients:[...probes].filter(([,v])=>v===entry.id).map(([probeId])=>({id:entry.id+'@probe:'+probeId,probeId,target:{state:entry.probeFailure?'failed':'relaying'}}))}});
  const peer=pluginPeer(executable,async(method,p)=>{
    if(method==='net.stream.close'){rejectedPeers.add(p.id);return {};}
    if(method==='net.tcp.open'){unexpectedOpens++;throw new Error('Temporary listeners may only forward tagged probes');}
    if(['logging.write','messages.publish'].includes(method))return {};
    if(method==='state.put'){
      if(p.topic==='network.tunnelService.v1'){
        if(failService){failService=false;failedAt=Date.now();throw new Error('Service unavailable');}
        serviceRetry||=Date.now()-failedAt;
      }
      const old=records.get(key(p));if((old?.revision||'0')!==p.expectedRevision)throw new Error('revisionConflict');
      const value={revision:String(BigInt(old?.revision||'0')+1n),value:p.value,present:true};records.set(key(p),value);
      if(!lostPut){lostPut=true;throw new Error('put committed but reply lost');}return {revision:value.revision};
    }
    if(method==='state.get'){
      if(p.key==='delete-test'&&lostRemove)removeChecked=true;
      return {record:records.get(key(p))||{revision:'0',present:false}};
    }
    if(method==='state.remove'){const old=records.get(key(p));if(old?.revision!==p.expectedRevision)throw new Error('revisionConflict');records.delete(key(p));if(p.key==='delete-test'){lostRemove=true;throw new Error('remove committed but reply lost');}return {};}
    if(method==='net.poll'){const entries=[...listeners.values()].filter(e=>e.operation.startsWith('probe-')&&!e.closed&&!e.injected);for(const e of entries)e.injected=true;return {items:entries.map(e=>({listenerId:e.id,streamId:'ordinary-'+e.id}))};}
    if(method==='net.listener.create'){
      creates++;const socket=net.createServer();await new Promise(resolve=>socket.listen(p.bind.port,p.bind.host,resolve));
      const entry={id:'listener-'+creates,operation:p.operationId,socket,closed:false,probeFailure:p.operationId.startsWith('probe-')&&(selectionMode==='bothFail'||selectionMode==='unknown'||selectionMode==='alternative'&&/-0\//.test(p.operationId)),address:{host:p.bind.host,port:socket.address().port}};listeners.set(p.operationId,entry);
      if(loseCreate){loseCreate=false;throw new Error('create committed but reply lost');}return snapshot(entry);
    }
    if(method==='net.listener.lookup'){if(failLookup)throw new Error('lookup lost');return snapshot(listeners.get(p.operationId));}
    if(method==='net.listener.cancel'){const entry=listeners.get(p.operationId);if(!entry)return {state:'retired',cleanupComplete:true};if(entry&&!entry.closed&&!holdCleanup){await new Promise(resolve=>entry.socket.close(resolve));entry.closed=true;}return snapshot(entry);}
    if(method==='net.listener.release')return {released:true};
    if(method==='net.listener.probe'){probes.set(p.operationId,p.listenerId);return {};}
    if(method==='net.listener.snapshot')return snapshot([...listeners.values()].find(e=>e.id===p.listenerId)).snapshot;
    if(method==='net.stream.status')return {state:'failed',failure:{code:selectionMode==='unknown'?'unknown':'targetConnectFailed',stage:selectionMode==='unknown'?'negotiation':'targetConnect',message:'Target failed',hint:null,diagnostic:null}};
    if(method==='ui.openView')return {viewId:'manager'};
    throw new Error('Unexpected network command RPC: '+method);
  });
  const request=(method,viewId,extra={})=>peer.request(method,{viewId,context,...extra});
  const event=data=>request('ui.event','manager',{data});
  let command=0;
  const ensure=(target={host:'127.0.0.1',port:8080},selectedRule=null)=>peer.request('commands.handle',{commandId:'ensure-'+(++command),name:'network.tcpForward.ensure.v1',context,payload:{version:1,target,suggestedName:'Docker · example',selectedRule}});
  const catalog=()=>request('ui.getView','manager').then(r=>r.data.catalog);
  const row=async id=>(await catalog()).rules.find(row=>row.rule.id===id);
  const save=async rule=>{const edit=await event({action:'edit.begin',rule});await event({action:'draft',rule,draftRevision:edit.data.draftRevision});await event({action:'save'});};
  try{
    const initialized=await peer.initialize({dataDirectory:directory,capabilities:['net.tcp.v1','net.listenerLifecycle.v1','ui.dialog.v1','commands.v1','sharedState.v1','ui.background.v1','ui.openView.v1']});
    assert(initialized.commandHandlers.includes('network.tcpForward.ensure.v1'));
    const grouped=initialized.commandHandlers.includes('network.tcpForward.ensure.v2');
    if(requireGrouped)assert(grouped,'The manifest requires grouped TCP commands');
    if(grouped)assert(initialized.commandHandlers.includes('network.rule.check.v1'));
    await assert.rejects(ensure(),/managerNotReady/);
    await request('ui.createView','manager',{viewType:'manager'});
    const first=await ensure();assert.equal(first.outcome,'accepted');assert.equal(first.disposition,'created');assert.equal(first.viewId,undefined);
    const attempts=await Promise.allSettled([ensure(),ensure()]);assert(attempts.every(r=>r.status==='fulfilled'||/changeBusy/.test(r.reason.message)));
    await until(()=>row(first.ruleId),r=>r?.run?.snapshot.state==='running'&&!r.run.queryError);
    assert.equal(creates,1);assert.equal((await catalog()).total,1);
    const reused=await ensure();assert.equal(reused.disposition,'reused');assert.equal(reused.ruleId,first.ruleId);
    await until(async()=>[...records.values()],values=>values.some(r=>r.value.rule?.id===first.ruleId&&r.value.run?.snapshot.state==='running')&&values.some(r=>r.value.publishState==='synced'));
    assert(lostPut,'Publisher must recover a committed put whose reply was lost');
    assert(serviceRetry>=200&&serviceRetry<4500,'Failed service CAS must retry with backoff before the next heartbeat');
    await save({id:'delete-test',serverId:'server',name:'temporary',revision:0,type:'socks5',bind:{host:'127.0.0.1',port:0}});
    await until(async()=>[...records.values()].some(r=>r.value.rule?.id==='delete-test'),Boolean);
    await event({action:'delete',id:'delete-test',revision:1});
    await until(async()=>removeChecked,Boolean);
    await until(()=>row(first.ruleId),r=>r?.run&&[...records.values()].some(v=>v.value.rule?.id===first.ruleId&&v.value.check?.ok));
    failLookup=true;await until(()=>row(first.ruleId),r=>Boolean(r.run?.queryError));await assert.rejects(ensure(),/tunnelStateUnknown/);assert.equal(creates,1);failLookup=false;
    await until(()=>row(first.ruleId),r=>!r.run?.queryError);
    const original=(await row(first.ruleId)).rule;
    await save({...original,name:'Renamed'});assert.equal((await ensure()).disposition,'reused','Name changes do not alter the active endpoint');
    const renamed=(await row(first.ruleId)).rule;
    await save({...renamed,target:{host:'127.0.0.1',port:9090}});await assert.rejects(ensure(),/ruleConflict/);
    await event({action:'stop',id:first.ruleId});await until(()=>row(first.ruleId),r=>r.run?.canStart);
    const changed=await ensure({host:'127.0.0.1',port:9090});assert.equal(changed.disposition,'started');await until(()=>row(first.ruleId),r=>r.run?.snapshot.state==='running');
    await request('ui.beforeClose','manager');await event({action:'start',id:'missing'}).catch(()=>{});await ensure({host:'127.0.0.1',port:9090});
    await request('ui.disposeView','manager');
    await until(async()=>[...listeners.values()].every(e=>e.closed),Boolean);
    await request('ui.createView','manager',{viewType:'manager'});
    await until(catalog,c=>c.rules.every(r=>!r.run||r.run.canStart));
    const second={...renamed,id:'manual-second',revision:0,target:{host:'127.0.0.1',port:9090}};await save(second);
    const selection=await ensure({host:'127.0.0.1',port:9090});assert.equal(selection.outcome,'selectionRequired');assert.equal(selection.candidateCount,2);
    const selected=await ensure({host:'127.0.0.1',port:9090},{id:'manual-second',revision:1});assert.equal(selected.ruleId,'manual-second');
    await assert.rejects(ensure({host:'127.0.0.1',port:9090},{id:'manual-second',revision:0}),/ruleConflict/);
    const revealed=await peer.request('commands.handle',{name:'network.rule.reveal.v1',commandId:'reveal',context,payload:{version:1,ruleId:'manual-second'}});assert.equal(revealed.viewId,'manager');assert.equal((await request('ui.getView','manager')).data.navigation.selected,'manual-second');
    await assert.rejects(ensure({host:'localhost',port:80}),/invalidParams/);
    const count=(await catalog()).total;
    const blocked=path.join(directory,'network-rules.json');blockTarget(blocked);await assert.rejects(ensure({host:'127.0.0.1',port:7070}),/storageUnavailable/);restoreTarget(blocked);assert.equal((await catalog()).total,count);
    await request('ui.disposeView','manager');await until(async()=>[...listeners.values()].every(e=>e.closed),Boolean);
    if(grouped){
      // Reopen a manager to verify v2 after the v1 lifecycle has fully stopped.
      await request('ui.createView','manager',{viewType:'manager'});await until(catalog,c=>c.rules.every(r=>!r.run||r.run.canStart));
      const ensureGroup=(port,selectedRule=null)=>peer.request('commands.handle',{commandId:'group-'+(++command),name:'network.tcpForward.ensure.v2',context,payload:{version:2,targets:[{host:'127.0.0.1',port},{host:'::1',port}],suggestedName:'Docker · grouped',selectedRule}});
      const ipv6={...renamed,id:'ipv6-existing',revision:0,target:{host:'::1',port:7071}};await save(ipv6);
      const countBefore=(await catalog()).total;
      const reuse6=await ensureGroup(7071);assert.equal(reuse6.ruleId,'ipv6-existing');assert.equal((await catalog()).total,countBefore);
      await until(()=>row(reuse6.ruleId),r=>r.run?.snapshot.state==='running');
      const v6row=await row(reuse6.ruleId),operation=[...listeners.values()].find(e=>!e.closed&&e.operation.startsWith(reuse6.ruleId+'/')).operation;
      const checked=await peer.request('commands.handle',{commandId:'check-v6',name:'network.rule.check.v1',context,payload:{version:1,ruleId:reuse6.ruleId,ruleRevision:v6row.rule.revision,runId:operation}});assert(['started','joined'].includes(checked.disposition));
      selectionMode='alternative';holdCleanup=true;const before=creates;
      const selecting=ensureGroup(7072);selecting.catch(()=>{});
      await until(()=>request('ui.getView','manager'),r=>r.data.creation?.phase==='closingProbe');
      assert.equal(creates,before+1,'No alternative listener may start before primary cleanup');
      await assert.rejects(ensure({host:'::1',port:7072}),/changeBusy/);
      await assert.rejects(ensureGroup(7072),/changeBusy/);
      const draft={...renamed,id:'intersecting',revision:0,target:{host:'::1',port:7072}};
      await assert.rejects(save(draft),/changeBusy/);const current=await request('ui.getView','manager');await event({action:'edit.cancel',draftRevision:current.data.draftRevision});
      holdCleanup=false;const fallback=await selecting;
      assert.equal(fallback.outcome,'accepted');assert.equal((await row(fallback.ruleId)).rule.target.host,'::1');assert.equal((await catalog()).total,countBefore+1);await until(()=>row(fallback.ruleId),r=>r.run?.snapshot.state==='running');assert.equal(creates,before+3);
      assert([...listeners.values()].filter(e=>e.operation.startsWith('probe-')).every(e=>e.closed));
      selectionMode='bothFail';const failed=await ensureGroup(7073);assert.equal((await row(failed.ruleId)).rule.target.host,'127.0.0.1');assert.equal((await catalog()).total,countBefore+2);await until(()=>row(failed.ruleId),r=>r.run?.snapshot.state==='running');
      selectionMode='unknown';const unknownBefore=creates;await assert.rejects(ensureGroup(7074),/tunnelStateUnknown/);assert.equal(creates,unknownBefore+1);assert.equal((await catalog()).total,countBefore+2);
      selectionMode='alternative';holdCleanup=true;const cancelled=ensureGroup(7075);cancelled.catch(()=>{});
      await until(()=>request('ui.getView','manager'),r=>r.data.creation?.phase==='closingProbe');
      await event({action:'cancelSelection'});assert.equal((await request('ui.getView','manager')).data.creation.cancelled,true);
      holdCleanup=false;await assert.rejects(cancelled,/cancelled/);assert.equal((await catalog()).total,countBefore+2);
      selectionMode='success';blockTarget(blocked);await assert.rejects(ensureGroup(7076),/storageUnavailable/);restoreTarget(blocked);assert.equal((await catalog()).total,countBefore+2);assert.equal((await request('ui.getView','manager')).data.creation,null);
      assert.equal(unexpectedOpens,0,'An ordinary local client must not reach a provisional target');
      for(const entry of [...listeners.values()].filter(e=>e.operation.startsWith('probe-'))){assert(entry.closed);if(entry.injected)assert(rejectedPeers.has('ordinary-'+entry.id));const socket=net.createServer();await new Promise(resolve=>socket.listen(entry.address.port,entry.address.host,resolve));await new Promise(resolve=>socket.close(resolve));}
      await request('ui.disposeView','manager');await until(async()=>[...listeners.values()].every(e=>e.closed),Boolean);
    }
    await peer.close();assert.equal(peer.child.exitCode,0);
    console.log('Network commands: background ownership, target reuse/concurrency, lost create/put, configuration revisions, selection, reveal, checks, storage failure and actual listener cleanup passed.');
  }finally{
    if(peer.child.exitCode===null)await peer.kill();
    for(const entry of listeners.values())if(entry.socket.listening)await new Promise(resolve=>entry.socket.close(resolve));
    assert.equal(path.dirname(directory),os.tmpdir());assert(path.basename(directory).startsWith('sodeck-network-commands-'));fs.rmSync(directory,{recursive:true,force:true});
  }
}
