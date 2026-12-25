import fs from 'node:fs';
import vm from 'node:vm';
import assert from 'node:assert/strict';
import {test} from 'node:test';

class Element {
  constructor(tag){this.tag=tag;this.children=[];this.dataset={};this.style={};this.attributes={};this.scrollTop=0;}
  append(...items){for(const item of items)this.insertBefore(item,null);}
  insertBefore(item,next){item.remove();const index=next?this.children.indexOf(next):this.children.length;this.children.splice(index,0,item);item.parent=this;}
  remove(){if(this.parent){const list=this.parent.children;list.splice(list.indexOf(this),1);this.parent=null;}}
  showModal(){this.open=true;}
  close(){this.open=false;}
  replaceChildren(...items){for(const child of [...this.children])child.remove();this.append(...items);}
  setAttribute(key,value){this.attributes[key]=value;}
  get lastElementChild(){return this.children.at(-1);}
  querySelectorAll(selector){const result=[];for(const child of this.children){if(selector==='[data-batch]'&&child.dataset.batch||selector==='[data-control]'&&child.dataset.control)result.push(child);result.push(...child.querySelectorAll(selector));}return result;}
  querySelector(selector){return selector==='.transfer-progress span'?this._transfer?.fill:null;}
}
const capabilities = {viewRead:true,viewChanged:true};
function fixture(mount={capabilities}){
  let now=0,revision=0,sequence=0;
  const timers=new Map(),requests=[],events=[],messages=[],directories=[];
  const scope={document:{body:new Element('body'),createElement:tag=>new Element(tag),createTextNode:()=>new Element('text'),activeElement:null},performance:{now:()=>now},addEventListener(){},removeEventListener(){},setTimeout(fn,delay){timers.set(++sequence,{fn,delay});return sequence;},clearTimeout(id){timers.delete(id);},SoDeckMotion:{observeMotion(){},captureMotion(){return new Map();},cancelMotion(){},settleMotion(){},enterMotion(){},exitMotion(){}}};
  scope.window=scope;vm.createContext(scope);vm.runInContext(fs.readFileSync('plugins/files/ui/transfer.js','utf8'),scope);
  const task={id:'batch',kind:'download',state:'running',current:'file.bin',completed:'0',failed:'0',skipped:'0',currentOperation:{id:'copy',received:'0',total:'10000',transfer:{phase:'transferring',commitState:'pending'}}};
  const listeners = new Map();
  scope.addEventListener=(name,listener)=>listeners.set(name,listener);
  scope.removeEventListener=(name,listener)=>{if(listeners.get(name)===listener)listeners.delete(name);};
  const page=()=>({revision:String(++revision),changeRevision:String(revision),tasks:[structuredClone(task)],directoryRevision:'0',next:null});
  const ui=new scope.FileTransfers({mount,host:new Element('host'),event:async params=>{events.push(params);return page();},request:async(method,params)=>{requests.push({method,...params});return page();},message:(...args)=>messages.push(args),refresh:async paths=>directories.push(paths)});
  return {ui,task,scope,timers,events,requests,messages,directories,page,Rate:scope.FileTransferRate,
    notify(revision){listeners.get('sodeck:viewChanged')?.({detail:{revision:String(revision)}});},
    resume(){listeners.get('sodeck:resumed')?.();},
    async fire(id){const {delay,fn}=timers.get(id);timers.delete(id);now+=delay;await fn();},
    tick:async(time,bytes)=>{now=time;if(bytes!=null)task.currentOperation.received=String(bytes);await (ui.ready?ui.readCurrent():ui.activate());},
    row:()=>ui.groups.active.list.children[0]||ui.groups.attention.list.children[0]||ui.groups.completed.list.children[0]};
}
test('task projection stays on the read-only bridge, downloads never reload remote directories',async()=>{
  const f=fixture();
  await f.tick(0);f.task.state='completed';await f.tick(350);
  assert.deepEqual(f.events,[]);
  assert.deepEqual(f.requests.map(q=>[q.method,q.action]),[['read','readTasks'],['read','readTasks']]);
  assert.deepEqual(f.directories,[]);
});
test('five idle minutes after the initial task read cause no further reads',async()=>{
  const f=fixture();
  let reads=0;
  f.ui.request=async(method,query)=>{
    assert.equal(method,'read');
    assert.equal(query.action,'readTasks');
    if (++reads===1) return {revision:'1',changeRevision:'1',tasks:[],next:null,directoryRevision:'0'};
    assert.equal(query.knownRevision,'1');
    return {revision:'1',changeRevision:'1',unchanged:true,directoryRevision:'0'};
  };
  await f.ui.activate();
  let elapsed=0;
  while(f.timers.size && elapsed<300000) {
    const [id,timer]=f.timers.entries().next().value;
    assert(timer.delay>=350);
    elapsed+=timer.delay;
    if(elapsed<=300000) await f.fire(id);
  }
  assert.equal(reads,1);
  assert.equal(f.timers.size,0);
  assert.equal(f.events.length,0);
  assert.equal(f.directories.length,0);
  f.ui.visibility(false);
  assert.equal(f.timers.size,0);
  f.ui.dispose();
});
test('a burst during an older read coalesces, and covered revisions never read twice',async()=>{
  const f=fixture(),first=Promise.withResolvers(),initial=9007199254740993n;
  let reads=0,latest=initial;
  f.ui.request=async()=>{
    if(++reads===1)return first.promise;
    return {revision:String(latest),changeRevision:String(latest),tasks:[]};
  };
  const mounting=f.ui.activate();
  for(let i=0;i<20;i++)f.notify(++latest);
  first.resolve({revision:String(initial),changeRevision:String(initial),tasks:[]});
  await mounting;
  assert.equal(reads,2);
  assert.equal(f.ui.revision,String(latest));
  f.notify(latest);f.notify(initial);
  assert.equal(reads,2);
  f.ui.visibility(false);
  f.notify(++latest);
  assert.equal(reads,2);
  await f.ui.visibility(true);
  assert.equal(reads,3);
  f.resume();await f.ui.pending;
  assert.equal(reads,4);
  f.ui.dispose();
  f.notify(++latest);f.resume();
  assert.equal(reads,4);
});
test('a notification already included in the current root does not queue a second read',async()=>{
  const f=fixture(),first=Promise.withResolvers();
  let reads=0;
  f.ui.request=async()=>{reads++;return first.promise;};
  const mounting=f.ui.activate();
  f.notify('2');
  first.resolve({revision:'2',changeRevision:'2',tasks:[]});
  await mounting;
  assert.equal(reads,1);
});
test('resuming during an older read recovers a lost notification with one additional root',async()=>{
  const f=fixture(),first=Promise.withResolvers();
  let reads=0;
  f.ui.request=async()=>++reads===1 ? first.promise : {revision:'2',changeRevision:'2',tasks:[]};
  const mounting=f.ui.activate();
  f.resume();f.resume();
  first.resolve({revision:'1',changeRevision:'1',tasks:[]});
  await mounting;
  assert.equal(reads,2);
  assert.equal(f.ui.revision,'2');
  assert.equal(f.timers.size,0);
});
test('missing, inconsistent or older change revisions never advance a task projection',async()=>{
  const f=fixture();
  await f.ui.activate();
  const row=f.row();
  for(const root of [
    {revision:'2'},
    {revision:'2',changeRevision:'3'},
    {revision:'02',changeRevision:'02'},
    {revision:'18446744073709551616',changeRevision:'18446744073709551616'},
    {revision:'0',changeRevision:'0'}
  ]){
    f.ui.request=async()=>({...root,tasks:[]});
    await f.ui.readCurrent();
    assert.equal(f.ui.revision,'1');
    assert.equal(f.row(),row);
    assert.equal(f.ui.warning.hidden,false);
  }
  f.ui.request=async()=>({revision:'2',changeRevision:'2',tasks:[]});
  f.notify('2'); await f.ui.pending;
  assert.equal(f.ui.revision,'2');
  assert.equal(f.ui.warning.hidden,true);
  assert.equal(f.row(),undefined);
  assert.equal(f.timers.size,0);
});
test('selection failure does not leave further reads paused',async()=>{
  const f=fixture();
  await f.tick(0);
  f.ui.selection=async()=>{throw new Error('Selection failed');};
  await assert.rejects(f.ui.start({kind:'copy',roots:['/source']}),/Selection failed/);
  assert.equal(f.ui.writes,0);
  await f.ui.readCurrent();
  assert.equal(f.requests.at(-1).action,'readTasks');
  assert(f.requests.length>1);
  assert.equal(f.events.length,0);
});
test('needsReview is not terminal while a receipt is outstanding',async()=>{
  const f=fixture();await f.tick(0);
  f.task.state='needsReview';f.task.awaitingReceipt=true;await f.tick(350);
  assert.match(f.ui.summary.textContent,/1 项进行中/);
  assert.equal(f.messages.length,0);
  f.task.awaitingReceipt=false;await f.tick(700);
  assert.equal(f.messages.length,1);
});
test('completed bytes awaiting a receipt stay visible in attention',async()=>{
  const f=fixture();await f.tick(0);
  f.task.state='completed';f.task.awaitingReceipt=true;await f.tick(350);
  assert.equal(f.ui.groups.completed.list.children.length,0);
  assert.equal(f.ui.groups.attention.list.children.length,1);
  assert.match(f.ui.summary.textContent,/1 项进行中/);
});
test('speed survives intermediate refreshes, converges to zero and resets per operation',()=>{
  const {Rate}=fixture(),rate=new Rate();
  assert.equal(rate.read({id:'a',received:'0'},0),null);
  assert.equal(rate.read({id:'a',received:'350'},350),null);
  assert.equal(rate.read({id:'a',received:'700'},700),1000);
  assert.equal(rate.read({id:'a',received:'1050'},1050),1000);
  for(let at=1400;at<=3500;at+=700)rate.read({id:'a',received:'700'},at);
  assert.equal(rate.rate,0);
  assert.equal(rate.read({id:'b',received:'1'},4000),null);
});
test('task nodes stay mounted and full bytes remain finalizing until a confirmed result',async()=>{
  const f=fixture();await f.tick(0,0);const row=f.row(),detail=row._transfer.detail,fill=row._transfer.fill,button=row._transfer.actions.children[0];
  await f.tick(700,700);assert.match(detail.textContent,/KiB\/s/);
  await f.tick(1050,1050);assert.match(detail.textContent,/KiB\/s/);assert.equal(f.row(),row);assert.equal(row._transfer.detail,detail);assert.equal(row._transfer.fill,fill);assert.equal(row._transfer.actions.children[0],button);
  f.task.currentOperation.transfer.phase='finalizing';await f.tick(1400,10000);
  assert.equal(row.dataset.progress,'1');assert.match(row._transfer.title.textContent,/正在校验与保存/);assert.doesNotMatch(detail.textContent,/秒|KiB\/s/);
  f.task.state='partial';f.task.lastError='磁盘写入失败';f.task.lastFailure={error:{stage:'flush'}};await f.tick(1750);
  assert.match(f.row()._transfer.error.textContent,/刷盘失败：磁盘写入失败/);assert(f.row()._transfer.meter.hidden);
  assert.equal(f.ui.rates.size,0);
});
test('context changes fence pending reads and clearing tasks releases row caches',async()=>{
  const f=fixture();await f.tick(0);
  const held=Promise.withResolvers();
  f.ui.request=()=>held.promise;
  const pending=f.ui.readCurrent();
  f.ui.request=async(method,params)=>{assert.equal(params.knownRevision,undefined);return f.page();};
  f.ui.invalidate();
  assert.equal(f.row(),undefined);
  held.resolve({revision:'1',tasks:[{...f.task,current:'stale'}]});await pending;
  assert.doesNotMatch(f.row()._transfer.title.textContent,/stale/);
  f.ui.request=async()=>({revision:'3',changeRevision:'3',tasks:[]});await f.ui.readCurrent();assert.equal(f.ui.last.size,0);assert.equal(f.ui.groups.active.list.children.length,0);
});
test('task paging applies one immutable snapshot or leaves the old revision intact',async()=>{
  const f=fixture();await f.tick(0);
  let expired=true;
  const queries=[];
  f.ui.request=async(method,q)=>{
    queries.push(q);
    if(!q.cursor)return {revision:'2',changeRevision:'2',tasks:[{...f.task,current:'staged'}],next:'2:1'};
    if(expired)throw Object.assign(new Error('cursor expired'),{data:{code:'cursorExpired'}});
    return {revision:'2',tasks:[{...f.task,id:'two'}]};
  };
  await f.ui.readCurrent();
  assert.doesNotMatch(f.row()._transfer.title.textContent,/staged/);
  assert.equal(f.ui.revision,'1');
  assert.deepEqual(f.messages,[]);
  expired=false;
  await f.fire(f.ui.timer);
  assert.deepEqual(queries.map(q=>[q.knownRevision,q.cursor]),[['1',undefined],[undefined,'2:1'],['1',undefined],[undefined,'2:1']]);
  assert.match(f.row()._transfer.title.textContent,/staged/);
  assert.equal(f.ui.revision,'2');
  assert.equal(f.ui.last.size,2);
  f.ui.request=async()=>({revision:'3',changeRevision:'3',tasks:[],next:'3:0'});
  await f.ui.readCurrent();
  assert.equal(f.ui.revision,'2');
  assert.match(f.ui.reason.textContent,/任务数据不完整/);
});
test('the candidate, hidden, frozen and disposed surfaces never read or retry',async()=>{
  const f=fixture();
  await f.ui.readCurrent();
  assert.equal(f.requests.length,0);
  assert.equal(f.timers.size,0);
  await f.ui.activate();
  assert(!f.timers.has(f.ui.timer));
  const held=Promise.withResolvers(),request=f.ui.request;
  f.ui.request=()=>held.promise;
  const pending=f.ui.readCurrent();
  f.ui.freeze(true);
  held.reject(new Error('late read'));
  await pending;
  assert.equal(f.timers.size,0);
  assert.deepEqual(f.messages,[]);
  assert(f.ui.warning.hidden);
  f.ui.request=request;
  f.ui.visibility(false);
  f.ui.freeze(false);
  assert.equal(f.requests.length,1);
  await f.ui.visibility(true);
  assert.equal(f.requests.length,2);
  f.ui.dispose();
  f.ui.visibility(false);f.ui.visibility(true);await f.ui.readCurrent();
  assert.equal(f.requests.length,2);
  assert.equal(f.timers.size,0);
  const legacy=fixture({capabilities:{viewRead:true}});
  await legacy.ui.activate();
  assert.match(legacy.ui.reason.textContent,/升级 SoDeck/);
  assert.equal(legacy.requests.length,0);
  assert.equal(legacy.events.length,0);
});
test('a disconnected page retains its last tasks and resumes one read on reconnect',async()=>{
  const f=fixture();await f.tick(0);
  const row=f.row();
  f.ui.connection(false,false);
  assert.equal(f.ui.active,false);
  assert.equal(f.row(),row);
  const count=f.requests.length;
  f.ui.connection(true,false);
  await f.ui.pending;
  await new Promise(resolve=>setImmediate(resolve)); await new Promise(resolve=>setImmediate(resolve));
  assert.equal(f.requests.length,count+1);
});
test('reads back off, fail locally and manual retry only reads',async()=>{
  const f=fixture(),request=f.ui.request;
  let calls=0;
  f.ui.request=async()=>{calls++;throw new Error('read failed');};
  await f.ui.activate();
  for(const delay of [250,1000,3000]){
    assert.equal(f.timers.get(f.ui.timer).delay,delay);
    await f.fire(f.ui.timer);
  }
  assert.equal(calls,4);
  assert.equal(f.timers.size,0);
  assert.deepEqual(f.messages,[]);
  f.ui.request=request;
  f.ui.retry.onclick();await f.ui.pending;
  assert.equal(f.events.length,0);
  assert(f.ui.warning.hidden);
  assert.equal(f.requests[0].action,'readTasks');
});
test('an in-flight task read cannot overwrite a command, and interruptions coalesce',async()=>{
  const f=fixture();await f.tick(0);
  const held=Promise.withResolvers(),command=Promise.withResolvers(),request=f.ui.request;
  f.ui.request=()=>held.promise;
  const reading=f.ui.readCurrent();
  for(let i=0;i<20;i++)f.ui.readCurrent();
  f.ui.event=()=>command.promise;
  const writing=f.ui.command({action:'cancelBatch',batchId:f.task.id});
  f.ui.request=request;
  held.resolve({revision:'2',tasks:[]});await reading;
  assert.equal(f.ui.revision,'1');
  assert.equal(f.requests.length,1);
  f.task.state='cancelled';command.resolve({});await writing;
  assert.equal(f.requests.length,2);
  assert.equal(f.row().dataset.phase,'cancelled');
});
test('a log page owns one slot, clicks never duplicate it, and late entries stay in the old dialog',async()=>{
  const f=fixture();await f.tick(0);
  let peak=0,active=0;
  const pending=[];
  f.ui.request=async(method,q)=>{
    assert.equal(method,'read');
    const held=Promise.withResolvers();
    pending.push({...held,...q});peak=Math.max(peak,++active);
    try{return await held.promise;}finally{active--;}
  };
  const taskPage=f.ui.readCurrent();
  const logPage=f.ui.showItems('old');
  void f.ui.items.more.onclick();
  const old=f.ui.items;
  old.finish();
  void f.ui.showItems('new');
  const take = predicate => pending.find(item => !item.done && predicate(item));
  const taskRequest = take(item => item.action === 'readTasks');
  taskRequest.done = true; taskRequest.resolve({revision:'1',changeRevision:'1',unchanged:true}); await taskPage;
  const oldRequest = take(item => item.action === 'readItems' && item.batchId === 'old');
  oldRequest.done = true; oldRequest.resolve({entries:[{item:{name:'obsolete'},state:'completed'}],offset:5,hasMore:false}); await logPage;
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(old.list.children.length,0);
  const newRequest = take(item => item.action === 'readItems' && item.batchId === 'new');
  assert(newRequest);
  newRequest.done = true; newRequest.resolve({entries:[{item:{name:'visible'},state:'completed'}],offset:90,hasMore:true});
  await new Promise(resolve=>setImmediate(resolve)); await new Promise(resolve=>setImmediate(resolve));
  assert.match(f.ui.items.list.children[0].textContent,/visible/);
  const more=f.ui.items.more.onclick();
  const nextRequest = take(item => item.action === 'readItems' && item.batchId === 'new' && item.offset === 90);
  nextRequest.done = true; nextRequest.resolve({entries:[],offset:90,hasMore:true});await more;
  assert.equal(f.ui.items.offset,90);
  assert.equal(f.ui.items.error.hidden,false);
  assert.equal(peak,2);
  f.ui.dispose();
  assert.equal(f.timers.size,0);
  assert.equal(f.scope.document.body.children.length,0);
});
test('directory changes survive hidden completion and eviction, and advance only on success',async()=>{
  const f=fixture({capabilities,visible:false,data:{directoryRevision:'3'}});
  f.ui.request=async(method,q)=>q.knownRevision?{revision:'8',changeRevision:'8',directoryRevision:'7',unchanged:true}:
    {revision:'8',changeRevision:'8',tasks:[],directoryRevision:'7',directoryFloor:'1',directories:[{path:'/old',revision:'2'},{path:'/new',revision:'7'}]};
  const paths=[];
  f.ui.refresh=async changed=>{paths.push([...changed]);if(paths.length===1)throw new Error('directory error');};
  await f.ui.activate();
  assert.equal(paths.length,0);
  await f.ui.visibility(true);await f.ui.refreshing;
  assert.equal(f.ui.directoryRevision,3n);
  assert.deepEqual(paths,[['/new']]);
  await f.ui.readCurrent();
  assert.equal(paths.length,1);
  f.ui.retry.onclick();await f.ui.pending;await f.ui.refreshing;
  assert.equal(f.ui.directoryRevision,7n);
  assert.deepEqual(paths,[['/new'],['/new']]);
  assert.equal(f.ui.warning.hidden,true);
  assert.deepEqual(f.events,[]);
  f.ui.request=async()=>({revision:'10',changeRevision:'10',tasks:[],directoryRevision:'10',directoryFloor:'9',directories:[]});
  f.ui.refresh=async changed=>paths.push(changed);
  await f.ui.readCurrent();await f.ui.refreshing;
  assert.equal(paths.at(-1),null,'Lost change history invalidates cached directories');
});
test('a newer directory change reconciles failed paths without advancing past a failed refresh',async()=>{
  for(const late of [false,true]){
    const f=fixture(),blocked=Promise.withResolvers(),calls=[];
    let revision=1;
    f.ui.request=async()=>({revision:String(revision),changeRevision:String(revision),tasks:[],directoryRevision:String(revision),
      directories:[{path:'/ui-target',revision:'1'},...(revision>1?[{path:'/',revision:'2'}]:[])]});
    f.ui.refresh=async paths=>{calls.push([...paths]);if(calls.length===1)return blocked.promise;};
    await f.ui.activate();
    const first=f.ui.refreshing;
    if(!late){
      blocked.reject(new Error('No such file')); await first;
      assert.equal(f.ui.directoryRevision,0n);
      assert.match(f.ui.reason.textContent,/No such file/);
    }
    f.notify(++revision);await f.ui.pending;
    if(late){blocked.reject(new Error('No such file'));await first;}
    await f.ui.refreshing;
    assert.deepEqual(calls,[['/ui-target'],['/ui-target','/']]);
    assert.equal(f.ui.directoryRevision,2n);
    assert.equal(f.ui.warning.hidden,true);
  }
});
test('unchanged local progress converges to zero and stops its sampling timer',async()=>{
  const f=fixture();await f.tick(0,0);await f.tick(700,700);
  const count=f.requests.length;
  for(let i=0;i<4;i++)await f.fire(f.ui.rateTimer);
  assert.match(f.row()._transfer.detail.textContent,/0\.0 KiB\/s/);
  assert.equal(f.requests.length,count);
  assert(!f.timers.has(f.ui.rateTimer));
  f.ui.visibility(false);
  assert.equal(f.ui.rates.size,0);
  f.ui.request=async()=>({revision:'2',changeRevision:'2',unchanged:true});
  await f.ui.visibility(true);
  assert.match(f.row()._transfer.detail.textContent,/测速中/);
});
