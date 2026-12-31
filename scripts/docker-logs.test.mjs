import {test} from 'node:test';import assert from 'node:assert/strict';
import {LogLayout} from '../plugins/docker/ui/logs-layout.js';
import {createLogClient} from '../plugins/docker/ui/logs-client.js';
import {createLogRangeForm} from '../plugins/docker/ui/logs-range.js';
import {buildLogRange} from '../plugins/docker/build.mjs';
import {execFileSync} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

test('log reads drain on freeze without replaying queued pages or interrupting a frozen export',async()=>{
  const calls=[],started=Promise.withResolvers(),pending=Promise.withResolvers();
  let showing=true;
  globalThis.sodeck={request:async(_,query)=>{
    calls.push(query.op);
    if(query.op==='window'){started.resolve();return pending.promise;}
    return query.op;
  }};
  try {
    const client=createLogClient(()=>true,()=>showing);
    const first=client.read({op:'window'});
    await started.promise;
    const skipped=assert.rejects(client.read({op:'status'}));
    const exporting=client.read({op:'export'});
    showing=false;
    pending.resolve('drained');
    assert.equal(await first,'drained');
    await skipped;
    assert.equal(await exporting,'export');
    showing=true;
    assert.equal(await client.read({op:'status'}),'status');
    client.dispose();
    await assert.rejects(client.read({op:'window'}));
    assert.deepEqual(calls,['window','export','status']);
  }finally{delete globalThis.sodeck;}
});

function formFixture(create = createLogRangeForm) {
  const nodes = Object.fromEntries(['log-range','log-from','log-to','log-at','log-custom','log-at-range'].map(id => [id,{value:'',hidden:false,validity:{valid:true},listeners:{},addEventListener(name,handler){this.listeners[name]=handler;}}]));
  const form = create({querySelector:selector=>nodes[selector.slice(1)]});
  const edit = (key,value) => {const field=nodes['log-'+key];field.value=value;field.listeners.input();};
  return {nodes,form,edit};
}

test('Docker range validation keeps epoch, rejects invalid input and does not change the accepted range',()=>{
  const {nodes,form,edit}=formFixture();
  form.restore({kind:'at',at:0});assert.deepEqual(form.read(),{kind:'at',at:0});
  for(const value of ['', '2024-02-30T12:00', '2024-01-01T24:00', '2024-01-01T12:00Z', '2024-01-01T12:00:00.1']){
    edit('at',value);assert.throws(()=>form.read(),/有效/);
    assert.deepEqual(form.value,{kind:'at',at:0});
  }
  edit('at','2024-01-01T12:00');nodes['log-at'].validity.valid=false;assert.throws(()=>form.read(),/有效/);
  for(const value of [{kind:'unknown'},{kind:'at',at:-1},{kind:'at',at:NaN},{kind:'at',at:1.5},{kind:'at',at:Number.MAX_SAFE_INTEGER},{kind:'recent',seconds:1},{kind:'custom',from:1,to:1}])assert.throws(()=>form.restore(value),/有效/);
  assert.deepEqual(form.value,{kind:'at',at:0});
});

for(const [zone,text] of Object.entries({UTC:'2024-11-03T06:30:45','Asia/Shanghai':'2024-11-03T14:30:45','Asia/Kathmandu':'2024-11-03T12:15:45','America/New_York':'2024-11-03T01:30:45'})){
  test(`Docker restored range retains absolute seconds in ${zone}`,()=>{
    const source=`
      import assert from 'node:assert/strict';
      import {createLogRangeForm} from ${JSON.stringify(new URL('../plugins/docker/ui/logs-range.js',import.meta.url).href)};
      ${formFixture.toString()}
      const {nodes,form,edit}=formFixture();
      const at=1730615445;
      form.restore({kind:'custom',from:at-30,to:at});
      assert.equal(nodes['log-to'].value,${JSON.stringify(text)});
      assert.deepEqual(form.read(),{kind:'custom',from:at-30,to:at});
      const next=form.read();form.accept(next);assert.deepEqual(form.read(),next);
      if(${JSON.stringify(zone)}==='America/New_York'){
        edit('from','2024-11-03T01:30:00');
        assert.deepEqual(form.read(),{kind:'custom',from:1730611800,to:at});
        form.restore({kind:'at',at});edit('at',nodes['log-at'].value);
        assert.deepEqual(form.read(),{kind:'at',at:at-3600});
        edit('at','2024-03-10T02:30');assert.equal(form.read().at,1710055800);
      }
    `;
    execFileSync(process.execPath,['--input-type=module','-e',source],{env:{...process.env,TZ:zone},windowsHide:true,stdio:'pipe'});
  });
}

test('Docker range asset is self-contained and preserves existing plugin files',async()=>{
  const directory=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-docker-range-'));
  try{
    fs.mkdirSync(path.join(directory,'ui'));fs.writeFileSync(path.join(directory,'ui','logs.html'),'keep');
    await buildLogRange(directory);
    assert.equal(fs.readFileSync(path.join(directory,'ui','logs.html'),'utf8'),'keep');
    const source=fs.readFileSync(path.join(directory,'ui','logs-range.js'),'utf8');
    const built=await import('data:text/javascript;base64,'+Buffer.from(source).toString('base64'));
    const {form}=formFixture(built.createLogRangeForm);form.restore({kind:'at',at:0});assert.deepEqual(form.read(),{kind:'at',at:0});
    assert.match(fs.readFileSync(path.join(directory,'ui','licenses','date-fns.LICENSE.md'),'utf8'),/MIT/);
  }finally{
    assert.equal(path.dirname(path.resolve(directory)),path.resolve(os.tmpdir()));
    fs.rmSync(directory,{recursive:true,force:true});
  }
});
test('wrapped records retain pixel anchors after prepending and remeasurement',()=>{const layout=new LogLayout();layout.reset(['a','b','c']);layout.measure(0,100);layout.measure(1,60);const anchor=layout.anchor(110);assert.deepEqual(anchor,{id:'b',pixel:10});layout.reset(['earlier','a','b','c']);assert.equal(layout.restore(anchor),133);layout.measure(0,80);assert.equal(layout.restore(anchor),190);assert.equal(layout.restore({id:'missing',pixel:0}),null);});
test('log client assembles bounded projection pages and preserves raw UTF8 across detail chunks',async()=>{const raw=Buffer.from('中文'.repeat(10)),calls=[];globalThis.sodeck={request:async(method,query)=>{calls.push({method,...query});if(query.op==='layout')return{revision:'2',ids:query.start?['c']:['a','b'],total:3,next:query.start?3:2};if(query.op==='window')return{revision:'2',next:query.start+1,rows:[{id:String(query.start)}],total:3};if(query.op==='detail'){const end=Math.min(query.offset+4,raw.length);return{id:query.record,dataBase64:raw.subarray(query.offset,end).toString('base64'),nextOffset:end,length:raw.length,done:end===raw.length};}return{};}};try{const client=createLogClient(()=>true);assert.deepEqual(await client.layout('2'),['a','b','c']);assert.equal((await client.rows('2',0,3)).length,3);assert.equal((await client.detail('a')).raw,raw.toString());assert(calls.every(c=>c.method==='read'));}finally{delete globalThis.sodeck;}});
test('local intent sequence advances without reusing observed nextIntent and disabled surfaces reject writes',async()=>{const calls=[];globalThis.sodeck={request:async(_,p)=>{calls.push(p);return{};}};try{const client=createLogClient(()=>true);client.update({nextIntent:'5'});await client.intent('logs.open',{range:{kind:'latest'}});client.update({nextIntent:'5'});await client.intent('logs.earlier');assert.deepEqual(calls.map(c=>c.intentSequence),['5','6']);await assert.rejects(createLogClient(()=>false).command('logs.open'),/不可操作/);}finally{delete globalThis.sodeck;}});
test('concurrent log reads stay within the host limit and disposal stops queued reads',async()=>{let active=0,maximum=0,calls=0,release;globalThis.sodeck={request:async()=>{calls++;maximum=Math.max(maximum,++active);await new Promise(r=>release=r);active--;return{};}};try{const client=createLogClient(()=>false,()=>true);const first=client.read({op:'status'}),second=client.read({op:'window'}),third=client.read({op:'detail'});await Promise.resolve();assert.equal(calls,1);client.dispose();release();await first;await assert.rejects(second,/已卸载/);await assert.rejects(third,/已卸载/);assert.equal(maximum,1);assert.equal(calls,1);const hidden=createLogClient(()=>true,()=>false);await assert.rejects(hidden.read({op:'status'}),/已卸载/);assert.equal(calls,1);const fresh=createLogClient(()=>true);const next=fresh.read({op:'status'});await Promise.resolve();release();await next;assert.equal(calls,2);}finally{delete globalThis.sodeck;}});

test('intent numbers stay exact and invalid or obsolete reads stop before another page',async()=>{
  const events=[];
  let page;
  globalThis.sodeck={request:async(method,p)=>{
    events.push(p);
    return page;
  }};
  try {
    const client=createLogClient(()=>true);
    client.update({nextIntent:'9007199254740993'});
    await client.intent('logs.open');
    client.update({nextIntent:'4'});
    await client.intent('logs.earlier');
    assert.deepEqual(events.map(e=>e.intentSequence),['9007199254740993','9007199254740994']);
    page={revision:'4',total:8,next:0,ids:[]};
    await assert.rejects(client.layout('4'),/不连续/);
    page={...page,next:2,ids:['10']};
    await assert.rejects(client.layout('4'),/不连续/);
    page={...page,next:1};
    const before=events.length;
    assert.equal(await client.layout('4',()=>false),null);
    assert.equal(events.length,before+1);
    page={id:'9',dataBase64:'YQ==',nextOffset:1,length:1,done:true};
    await assert.rejects(client.detail('10'),/不连续/);
    page.id='10';
    page.done=false;
    await assert.rejects(client.detail('10'),/不连续/);
  } finally { delete globalThis.sodeck; }
});

test('export requires contiguous receipts and releases the frozen token on failure',async()=>{
  const {exportLogs}=await import('../plugins/docker/ui/logs-export.js');
  const calls=[];
  const client={
    command:async(action,p)=>{ calls.push([action,p]); return {token:'t',length:1}; },
    read:async()=>({dataBase64:'YQ==',nextOffset:1,done:true})
  };
  globalThis.sodeck={request:async(method,p)=>{
    calls.push([p.action,p]);
    if(p.action==='begin')return{id:'s'};
    if(p.action==='cancel')return{state:'cancelled'};
    return{state:'receiving',receivedBytes:'0'};
  }};
  try {
    await assert.rejects(exportLogs(client,{revision:'7'},{record:'12'},new AbortController().signal,()=>assert.fail()),/导出未完成/);
    assert.equal(calls[0][1].revision,'7');
    assert.equal(calls[0][1].record,'12');
    assert.deepEqual(calls.map(c=>c[0]),['logs.export.begin','begin','status','append','cancel','logs.export.end']);
    assert.deepEqual(calls.at(-1)[1],{token:'t'});
  } finally { delete globalThis.sodeck; }
});
