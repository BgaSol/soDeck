// Real plugin process; deliberately lose observation replies after a mutation is accepted.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {pluginPeer, until} from './docker-process.mjs';

const executable = process.env.SODECK_TEST_FILES_EXECUTABLE;
if (!executable) throw new Error('Set SODECK_TEST_FILES_EXECUTABLE to the native files plugin executable');
const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'sodeck-files-process-'));
const context = {workspaceId:'files-test',serverId:'server',connectionId:'connection',generation:1};
const operations = new Map(), mutations = [];
let number = 0, losePoll = true, loseRelease = true, copyOutcome='holding';
const copies=[], updates=[], fileCalls=[], changes=[];
const ack = Promise.withResolvers(), admitting = Promise.withResolvers(), allowStart = Promise.withResolvers();
let pauseStart = true;
let busyRequests = 0, peak = 0, editorSaving = true;
const copySnapshot=op=>({id:op.id,state:copyOutcome==='holding'?'running':copyOutcome==='failed'?'failed':'completed',received:'20',total:'20',transfer:{phase:copyOutcome==='completed'?'finished':'finalizing',stage:copyOutcome==='completed'?'finished':'flush',commitState:copyOutcome==='completed'?'committed':copyOutcome==='failed'?'notCommitted':'pending',commitAttempted:copyOutcome==='completed'},...(copyOutcome==='failed'?{error:{code:'noSpace',message:'disk full',stage:'flush',osCode:28,effect:'none',retryable:true}}:{result:{size:'20'}})});
const peer = pluginPeer(executable, async (method, p) => {
  if (method === 'ui.changed') {
    changes.push(p);
    if (changes.length === 1) throw new Error('Lost first acceptance');
    return {accepted:true,revision:p.revision};
  }
  if (method === 'logging.write' || method === 'messages.publish') return {};
  if (method === 'ui.updateView') {
    updates.push(p);
    peak = Math.max(peak, ++busyRequests);
    if (updates.length === 1) await ack.promise;
    busyRequests--;
    return {accepted:true};
  }
  fileCalls.push(method);
  if (!method.startsWith('files.')) throw new Error('Unexpected call: '+method);
  const action = method === 'files.operations' ? 'operation.'+p.action : method.slice('files.'.length);
  if (action === 'open') return {id:p.viewId === 'browser' ? 'files' : p.viewId};
  if (action === 'close') return {};
  if (action === 'editor' && p.action === 'save.status') return {state:editorSaving?'running':'idle'};
  if (action === 'batch.begin' && pauseStart) {
    pauseStart = false;
    admitting.resolve();
    await allowStart.promise;
  }
  if (action.startsWith('batch.')) return {};
  if (action === 'operation.start') {
    const id = String(++number);
    const mutation = p.operation.kind === 'createEmpty';
    if (mutation) mutations.push(p.requestId);
    const copy=p.operation.kind==='copyFile';if(copy)copies.push(p.requestId);
    const result = mutation ? {done:true} : {attrs:p.operation.endpoint?.path==='/source'?{kind:'file',size:'20',stamp:'stable'}:null};
    operations.set(id,{id,state:'completed',result,requestId:p.requestId,mutation,copy});
    return copy?copySnapshot(operations.get(id)):{id,state:'running'};
  }
  if (action === 'operation.poll' || action === 'operation.lookup') {
    const op = action === 'operation.lookup' ? [...operations.values()].find(v=>v.requestId===p.requestId) : operations.get(p.operationId);
    assert(op, 'Original operation must still be available');
    if (op.mutation && losePoll) throw Object.assign(new Error('Simulated connection interruption'),{code:-32003,data:{dispatch:'unknown'}});
    return op.copy?copySnapshot(op):op;
  }
  if (action === 'operation.release') {
    const op=operations.get(p.operationId);operations.delete(p.operationId);
    if (op?.mutation&&loseRelease) { loseRelease=false;throw Object.assign(new Error('Release reply lost'),{code:-32003,data:{dispatch:'unknown'}}); }
    if (!op) throw Object.assign(new Error('Already released'),{code:-32003,data:{code:'expired'}});
    return {};
  }
  if (action === 'operation.cancel') return {};
  throw new Error('Unexpected files action: '+action);
});
const request = (method, data={}) => peer.request(method,{viewId:'browser',viewType:'files',context,...data});
const event = (data, scope={}) => request('ui.event',{...scope,data}).then(r=>{
  assert.equal(r.metadata?.busy, undefined);
  return r.data;
});
const read = async (query={action:'readTasks'}, scope={}, observe=false)=>{
  const response = await request('ui.getView',{...scope,data:{read:query,...(observe?{observe}:{})}});
  assert.deepEqual(Object.keys(response), ['data']);
  assert(Buffer.byteLength(JSON.stringify(response.data)) <= 24*1024);
  return response.data;
};
const editor = {viewId:'edit',viewType:'editor',params:{path:'/draft'}};
const other = {viewId:'other',context:{...context,workspaceId:'other'}};
const sibling = {viewId:'sibling'};
const clipboard = {action:'clipboardStatus',revision:'desktop-7',targetPath:'/dest'};
const stale = {data:{code:'staleContext'}};
try {
  await peer.initialize({dataDirectory:directory,});
  await assert.rejects(read(clipboard),stale);
  const mounted = await request('ui.createView');
  const empty = await read();
  assert.deepEqual(empty.tasks, []);
  assert.equal(mounted.metadata.busy, undefined);
  assert.equal(mounted.data.tasks, undefined);
  assert.equal(mounted.data.directoryRevision,empty.directoryRevision);
  assert.equal((await read({action:'readTasks',knownRevision:empty.revision})).unchanged,true);
  await assert.rejects(read({action:'startBatch',parameters:{kind:'createEmpty',path:'/forbidden'}}));
  await assert.rejects(read({action:'readTasks',offset:0}));
  await assert.rejects(read(undefined,{viewId:'missing'}));
  await assert.rejects(read(undefined,{context:{...context,generation:2}}));
  await assert.rejects(event({action:'readTasks'}));
  assert.deepEqual(await request('ui.getView'),mounted);
  assert.deepEqual(fileCalls,['files.open']);
  assert.deepEqual(updates,[]);
  await request('ui.createView',editor);
  await request('ui.createView',other);
  await request('ui.createView',sibling);
  const opened = fileCalls.slice();
  assert.equal((await read(clipboard)).remote,false);
  await assert.rejects(event(clipboard));
  await event({action:'selection.begin',selectionId:'copy'});
  await event({action:'selection.append',selectionId:'copy',roots:['/source']});
  await event({action:'copyEntries',selectionId:'copy',revision:clipboard.revision});
  await event({action:'selection.release',selectionId:'copy'});
  for (const extra of [{revision:7},{targetPath:null},{offset:0},{selectionId:'other'}]) {
    await assert.rejects(read({...clipboard,...extra}),{data:{code:'invalidParams'}});
  }
  for (const field of ['workspaceId','serverId','connectionId','generation']) {
    await assert.rejects(read(clipboard,{context:{...context,[field]:field==='generation'?2:'another'}}),stale);
  }
  for (const scope of [editor,{viewId:editor.viewId},{viewType:'editor'}]) {
    await assert.rejects(read(clipboard,scope),stale);
  }
  assert.equal((await read(clipboard,other)).remote,false);
  assert.equal((await read({...clipboard,targetPath:'/source/child'})).remote,false);
  assert.equal((await read({...clipboard,revision:'desktop-8'})).remote,false);
  const copied = {remote:true,clipboardId:'copy',kind:'copy'};
  assert.deepEqual(await read(clipboard),copied);
  assert.deepEqual(await read(clipboard,sibling,true),copied);
  const paste = {action:'pasteEntries',selectionId:'paste',clipboardId:'copy',revision:clipboard.revision};
  await assert.rejects(read(paste));
  assert.deepEqual(await event(paste),{selectionId:'paste',kind:'copy'});
  await event({action:'selection.release',selectionId:'paste'});
  assert.deepEqual(await read(),empty);
  assert.deepEqual(fileCalls,opened);
  assert.deepEqual(updates,[]);
  assert.deepEqual(changes,[]);
  const known={action:'readTasks',knownRevision:empty.revision};
  const observedRoot=await read(known,{},true);
  assert.equal(observedRoot.unchanged,true);
  assert.equal(observedRoot.changeRevision,empty.revision);
  await read(known,{},true);
  await read(undefined,editor,true);
  await read(undefined,other,true);
  const starting = event({action:'startBatch',parameters:{kind:'createEmpty',path:'/new.txt'}});
  await admitting.promise;
  assert.deepEqual((await read(undefined,sibling)).tasks,[],'Local reads must not wait for remote admission');
  assert.deepEqual(await read(clipboard,sibling,true),copied);
  allowStart.resolve();
  const {batchId} = await starting;
  const batch = await until(()=>read(),r=>r.tasks.some(t=>t.id===batchId&&['failed','partial','needsReview'].includes(t.state)));
  assert.equal(batch.tasks.find(t=>t.id===batchId).state,'needsReview','Lost mutation poll must not become a retryable failure');
  assert.equal(batch.tasks[0].awaitingReceipt,true);
  await until(()=>changes,list=>list.length>=3);
  assert.deepEqual(changes[0],changes[2],'Lost acceptance retries the original identity');
  assert.deepEqual(changes.slice(0,2).map(c=>c.viewId).sort(),['browser','edit']);
  for (const change of changes) {
    assert.deepEqual(change.expectedContext,context);
    assert.match(change.revision,/^[1-9][0-9]*$/);
    assert(BigInt(change.revision)<=BigInt(batch.changeRevision));
  }
  assert.deepEqual(await read(undefined,editor),batch);
  assert.deepEqual(await read(undefined,sibling),batch);
  assert.equal((await request('ui.beforeClose',sibling)).metadata.busy,false);
  assert.deepEqual((await read(undefined,other)).tasks,[]);
  await assert.rejects(read({action:'readItems',batchId},other));
  await assert.rejects(event({action:'readItems',batchId}));
  await assert.rejects(read({action:'cancelBatch',batchId}));
  await until(()=>updates,list=>list.length>0);
  assert.deepEqual(updates,[{viewId:'browser',metadata:{busy:true}}]);
  assert.equal((await request('ui.beforeClose')).metadata.busy,true);
  assert.equal((await request('ui.beforeClose',other)).metadata.busy,false);
  await assert.rejects(event({action:'retryFailed',batchId}),/确认|核对|未知/);
  await assert.rejects(event({action:'clearBatch',batchId}),/确认|核对|运行/);
  assert.equal(mutations.length,1);
  const receiptId=batch.tasks.find(t=>t.id===batchId).receiptId;
  assert.equal(typeof receiptId,'string','Each pending decision must identify the original wait');
  await assert.rejects(event({action:'confirmBatch',batchId,receiptId:'unrelated'}));
  losePoll = false;
  await event({action:'confirmBatch',batchId,receiptId});
  await until(()=>read(),r=>r.tasks.some(t=>t.id===batchId&&t.state==='needsReview'&&t.error?.includes('释放')));
  assert.equal(mutations.length,1);
  const releaseId=(await read()).tasks.find(t=>t.id===batchId).receiptId;
  assert.notEqual(releaseId,receiptId);
  await assert.rejects(event({action:'confirmBatch',batchId,receiptId}));
  await event({action:'confirmBatch',batchId,receiptId:releaseId});
  const confirmed = await until(()=>read(),r=>r.tasks.some(t=>t.id===batchId&&t.state==='completed'));
  assert.equal(confirmed.tasks.find(t=>t.id===batchId).completed,'1');
  await assert.rejects(event({action:'retryFailed',batchId}));
  assert.equal((await request('ui.beforeClose')).metadata.busy,false);
  assert.equal(updates.length,1);
  ack.resolve();
  await until(()=>updates,list=>list.length>=2);
  assert.equal(peak,1);
  assert.deepEqual(updates[1],{viewId:'browser',metadata:{busy:false}});
  assert.notEqual(confirmed.directoryRevision,empty.directoryRevision);
  assert.equal(changes.length,3,'No further private changes without another observed read');
  await read(undefined,editor,true);
  await event({action:'clearBatch',batchId});
  const cleared=await read(undefined, editor);
  await until(()=>changes,list=>list.length>=4);
  assert.deepEqual(changes[3],{viewId:'edit',expectedContext:context,revision:cleared.changeRevision});
  assert.equal(cleared.directoryRevision,confirmed.directoryRevision);
  assert.deepEqual(cleared.directories,confirmed.directories);
  await assert.rejects(read({action:'readItems',batchId}));
  assert.equal(mutations.length,1,'Confirming a result must never replay its mutation');
  await assert.rejects(event({action:'startBatch',parameters:{kind:'move',roots:['/source'],targetPath:'/dest'}}),/无覆盖|不支持/);
  await assert.rejects(event({action:'startBatch',parameters:{kind:'rename',path:'/source',destination:'/dest'}}),/无覆盖|不支持/);
  const copying=await event({action:'startBatch',parameters:{kind:'copy',roots:['/source'],targetPath:'/dest'}});
  const full=await until(()=>read(),r=>r.tasks.some(t=>t.id===copying.batchId&&t.currentOperation?.received==='20'));
  const observed=full.tasks.find(t=>t.id===copying.batchId);assert.equal(observed.state,'running');assert.equal(observed.currentOperation.transfer.phase,'finalizing');assert.equal(observed.transferredBytes,'20');assert.equal(observed.completedBytes,'0');
  copyOutcome='failed';
  await until(()=>read(),r=>r.tasks.some(t=>t.id===copying.batchId&&t.state==='partial'));
  const journal=await read({action:'readItems',batchId:copying.batchId});assert.equal(journal.entries[0].failure.error.stage,'flush');assert.equal(journal.entries[0].failure.error.osCode,28);assert.equal(journal.entries[0].copy.transfer.commitState,'notCommitted');
  // Queue a retry behind an active copy, then clear its source history.
  copyOutcome='holding';
  const blocker = await event({action:'startBatch',parameters:{kind:'copy',roots:['/source'],targetPath:'/other'}});
  await until(()=>read(),r=>r.tasks.some(t=>t.id===blocker.batchId&&t.currentOperation?.received==='20'));
  const retry = await event({action:'retryFailed',batchId:copying.batchId});
  await event({action:'clearBatch',batchId:copying.batchId});
  await assert.rejects(read({action:'readItems',batchId:copying.batchId}));
  copyOutcome='completed';
  const done=await until(()=>read(),r=>r.tasks.some(t=>t.id===retry.batchId&&['completed','failed','partial'].includes(t.state)));
  const completed=done.tasks.find(t=>t.id===retry.batchId);
  assert.equal(completed.state,'completed',completed.error);
  assert.equal(completed.transferredBytes,'20');
  assert.equal(completed.completedBytes,'20');
  assert.equal(completed.currentOperation.transfer.phase,'finished');
  assert.equal(copies.length,3);
  // A shared task list must not own another view's busy or its newer draft.
  const editing = await request('ui.event',{...editor,data:{action:'editorState',editRevision:7}});
  assert.equal(editing.metadata.dirty,true);
  assert.equal(editing.metadata.busy,undefined);
  const editorUpdates = () => updates.filter(u=>u.viewId===editor.viewId).map(u=>u.metadata);
  await until(editorUpdates,list=>list.length>0);
  assert.deepEqual(editorUpdates(),[{busy:true}]);
  copyOutcome='holding';
  const editCopy = await event({action:'startBatch',parameters:{kind:'copy',roots:['/source'],targetPath:'/dest'}},editor);
  await until(()=>read(),r=>r.tasks.some(t=>t.id===editCopy.batchId&&t.currentOperation?.received==='20'));
  editorSaving=false;
  await event({action:'editorState',editRevision:8},editor);
  assert.equal((await request('ui.beforeClose',editor)).metadata.busy,true);
  assert.equal((await request('ui.beforeClose')).metadata.busy,false);
  copyOutcome='completed';
  await until(editorUpdates,list=>list.length>1);
  assert.deepEqual(editorUpdates(),[{busy:true},{busy:false}]);
  assert.equal((await request('ui.beforeClose',editor)).metadata.dirty,true);
  await request('ui.endConnection',editor);
  await request('ui.createView',editor);
  await assert.rejects(read(undefined,editor),{data:{code:'staleContext'}});
  assert.equal((await request('ui.getView',editor)).data.connectionEnded,true);
  await request('ui.disposeView',editor);
  await request('ui.disposeView',sibling);
  await assert.rejects(read(undefined,sibling),{data:{code:'staleContext'}});
  await assert.rejects(read(clipboard,sibling),stale);

  // A reconnect may observe the original receipt, never replay the write.
  losePoll=true;
  const old = await event({action:'startBatch',parameters:{kind:'createEmpty',path:'/before-reconnect'}});
  await until(()=>read(),r=>r.tasks.some(t=>t.id===old.batchId&&t.awaitingReceipt));
  const next = {context:{...context,connectionId:'next',generation:2}};
  await request('ui.createView',next);
  await assert.rejects(read(),{data:{code:'staleContext'}});
  await assert.rejects(read(clipboard),stale);
  assert.equal((await read(clipboard,next)).remote,false);
  await assert.rejects(request('ui.createView'),{data:{code:'staleContext'}});
  await assert.rejects(event({action:'confirmBatch',batchId:old.batchId}));
  losePoll=false;
  const pending=(await read(undefined,next)).tasks.find(t=>t.id===old.batchId);
  await event({action:'confirmBatch',batchId:old.batchId,receiptId:pending.receiptId},next);
  const after = await until(()=>read(undefined,next),r=>r.tasks.some(t=>t.id===old.batchId&&!t.awaitingReceipt&&['completed','needsReview'].includes(t.state)));
  assert.equal(mutations.length,2);
  assert.equal(after.directoryRevision,'0','An old receipt may not refresh a new connection');
  await assert.rejects(event({action:'retryFailed',batchId:old.batchId},next));
  await request('ui.endConnection',next);
  await assert.rejects(read(undefined,next),{data:{code:'staleContext'}});
  await assert.rejects(read(clipboard,next),stale);
  await assert.rejects(request('ui.createView',next),{data:{code:'staleContext'}});
  const last = {context:{...context,connectionId:'last',generation:3}};
  await request('ui.createView',last);
  assert.equal((await read(undefined,last)).directoryRevision,'0');
  await request('ui.disposeView',last);
  await assert.rejects(read(undefined,last),{data:{code:'staleContext'}});
  await request('ui.disposeView',other);
  console.log('Files process passed: read isolation, editor drafts, concurrent busy changes, original receipts across reconnect, committed logs and safe retries.');
  await peer.close();
} finally {
  if (peer.child.exitCode === null) { peer.child.kill(); await new Promise(resolve=>peer.child.once('exit',resolve)); }
  assert.equal(path.dirname(directory),os.tmpdir());
  assert(path.basename(directory).startsWith('sodeck-files-process-'));
  fs.rmSync(directory,{recursive:true,force:true});
}
