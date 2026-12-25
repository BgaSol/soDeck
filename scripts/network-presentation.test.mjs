import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';
const context=vm.createContext({});vm.runInContext(fs.readFileSync('plugins/network-proxy/ui/presentation.js','utf8'),context);
const P=context.NetworkPresentation;
const rule={id:'rule',revision:1,name:'<untrusted>',type:'tcpForward',bind:{host:'127.0.0.1',port:0},target:{host:'new.example',port:80}};
const ui=row=>({catalog:{rules:[row],total:1,offset:0,checks:{}},selected:'rule',draft:null,busy:new Set(),targets:new Map(),copied:new Map(),feedback:new Map()});
test('state and action eligibility follow cleanup facts, not label or optimistic ACK',()=>{
  for(const [snapshot,extra,wanted,start]of [
    [{state:'starting'},{},'starting',false],
    [{state:'running'},{},'running',false],
    [{state:'running'},{stopRequested:true},'stopping',false],
    [{state:'closed',cleanupComplete:true},{stopRequested:true,canStart:false},'stopping',false],
    [{state:'running'},{queryError:'lost'},'unknown',false],
    [{state:'closed',cleanupComplete:true},{stopRequested:true,canStart:true},'closed',true],
  ]){const row={rule,run:{snapshot,...extra}};assert.equal(P.state(row),wanted);assert.equal(P.canStart(row),start);}
  assert(P.canStart({rule}));
});
test('inline rows use native sibling controls, escaped content and the fixed run target',()=>{
  const row={rule,name:rule.name,run:{rule:{...rule,target:{host:'old.example',port:3306}},snapshot:{state:'running',address:{host:'::1',port:13306}}}};
  const html=P.manager(ui(row));
  assert.match(html,/old\.example:3306/);assert(!html.includes('new.example:80'));
  assert.match(html,/\[::1\]:13306/);assert(!html.includes('<untrusted>'));assert.match(html,/&lt;untrusted&gt;/);
  assert.match(html,/data-dom-key="run:rule"/);assert(!html.includes('role="button"'));
  assert.match(html,/data-action="stop"/);assert.match(html,/data-action="edit"/);assert.match(html,/data-action="delete"[^>]*disabled/);
  assert.equal(P.address({host:'2001:db8::1',port:80}),'[2001:db8::1]:80');
});
test('unconfirmed state retains last entry but does not expose a fresh copy or check action',()=>{
  const html=P.manager(ui({rule,name:'rule',run:{queryError:'query failed',snapshot:{state:'running',address:{host:'127.0.0.1',port:1080},sent:100}}}));
  assert.match(html,/状态待确认/);assert.match(html,/已过期/);assert.match(html,/data-action="copy"[^>]*disabled/);assert.match(html,/data-action="check"[^>]*disabled/);
});
test('check failures belong only to the currently running listener',()=>{
  const snapshot={state:'starting',listenerId:'first'};
  const page=ui({rule,run:{rule,snapshot}});
  page.catalog.checks.rule={listenerId:'first',ok:false,failure:{message:'forwarding denied'}};
  const starting=P.manager(page);
  assert.match(starting,/data-action="stop"/);
  assert.doesNotMatch(starting,/forwarding denied/);
  snapshot.state='running';
  assert.match(P.manager(page),/forwarding denied/);
  snapshot.listenerId='next';
  assert.doesNotMatch(P.manager(page),/forwarding denied/);
});
test('committed save with lost reply and failed reconciliation stays frozen until observed without replay',async()=>{
  const events=new Map(),globalEvents=new Map(),flushes=[];let timer,painted,failSnapshot=false,backendRevision='1',saveCount=0,draftCount=0,savedReceipt=null;
  const original={id:'r',serverId:'s',revision:1,name:'initial',type:'socks5',bind:{host:'127.0.0.1',port:0}};
  let backendDraft=structuredClone(original);
  const form={reportValidity:()=>true,values:{name:'initial',bindHost:'127.0.0.1',auto:'on'}};
  const root={contains:()=>false,querySelector:s=>s==='form'?form:null,addEventListener:(key,handler)=>events.set(key,handler)};
  const error={hidden:true};
  const snapshot=()=>({revision:backendRevision,changeRevision:backendRevision,saveReceipt:savedReceipt,catalog:{rules:[{rule:original,name:'initial'}]},draft:backendDraft,draftRevision:backendRevision,navigation:{selected:'r'},navigationRevision:'1',dirty:!!backendDraft,writePending:false});
  const c={
    document:{querySelector:s=>s==='#app'?root:error,activeElement:{},documentElement:{style:{setProperty(){}}}},
    SoDeckMotion:{observeMotion(){}},SoDeckDOM:{DomRegion:class{update(){}dispose(){}}},
    NetworkPresentation:{ready:()=>false,manager:ui=>{painted={draft:structuredClone(ui.draft),saving:ui.saving,saveUncertain:ui.saveUncertain};return ''; }},
    FormData:class{constructor(f){this.v=f.values;}get(key){return this.v[key];}has(key){return Object.hasOwn(this.v,key);}},
    sodeck:{prepared(){},flushed:(...args)=>flushes.push(args),request:async(method,data)=>{
      assert.equal(method,data.action==='snapshot'?'read':'event');
      if(data.action==='draft'){draftCount++;assert(backendDraft);assert.equal(data.draftRevision,backendRevision);backendDraft=data.rule;backendRevision=String(+backendRevision+1);return snapshot();}
      if(data.action==='save'){saveCount++;savedReceipt={requestId:data.requestId,draftRevision:data.draftRevision,ruleId:'r',state:'committed',ruleRevision:2};backendDraft=null;backendRevision=String(+backendRevision+1);failSnapshot=true;throw new Error('save reply lost');}
      if(data.action==='snapshot'){if(failSnapshot){failSnapshot=false;throw new Error('lookup reply lost');}return snapshot();}
      throw new Error('unexpected action '+data.action);
    }},
    addEventListener:(key,handler)=>globalEvents.set(key,handler),
    CSS:{escape:s=>s},BigInt,structuredClone,Date,clearTimeout,setTimeout:fn=>(timer=fn,1),crypto:{randomUUID:()=>"req-1"},
  };
  vm.runInNewContext(fs.readFileSync('plugins/network-proxy/ui/view.js','utf8'),c);
  const drain=()=>new Promise(resolve=>setImmediate(resolve));
  globalEvents.get('sodeck:mount')({detail:{data:snapshot(),context:{serverId:'s'},visible:true,readOnly:false}});
  globalEvents.get('sodeck:surfaceReady')();await drain();
  events.get('submit')({preventDefault(){}});await drain();await drain();
  assert(painted.saving&&painted.saveUncertain);assert.equal(backendDraft,null);
  form.values.name='continued edit';events.get('input')({target:{closest:()=>form}});await drain();assert.equal(draftCount,1);
  assert.equal(typeof timer,'function');
  const receipt=savedReceipt;
  savedReceipt={...receipt,requestId:'another'};
  timer();await drain();assert(painted.saving&&painted.saveUncertain&&painted.draft,'unrelated receipts must not unlock or clear the form');
  savedReceipt={...receipt,ruleRevision:1};
  globalEvents.get('sodeck:resumed')();await drain();assert(painted.saving&&painted.saveUncertain,'original rule version is not a committed save');
  savedReceipt=receipt;
  globalEvents.get('sodeck:resumed')();await drain();assert.equal(painted.draft,null);assert(!painted.saving&&!painted.saveUncertain);
  assert.equal(saveCount,1);assert.equal(draftCount,1);assert(error.hidden);
  globalEvents.get('sodeck:flush')({detail:{id:'after-recovery'}});await drain();
  assert.deepEqual(flushes,[['after-recovery']],'Recovered save does not leave a rejected queue blocking close or transfer');
});
test('idle page, visibility, composing, freeze rollback and unmount respect one outstanding snapshot',async()=>{
  const events=new Map(),fields=new Map(),reads=[],flushes=[];
  const root={contains:()=>false,querySelector:()=>null,addEventListener:(k,fn)=>fields.set(k,fn)};
  let displayed,hold;
  const sdk={prepared(){},flushed:(...args)=>flushes.push(args),request:async(method,params)=>{
    assert.equal(method,'read');assert.equal(params.action,'snapshot');reads.push(params);
    if(hold)return new Promise(resolve=>hold=resolve);
    return data(String(reads.length));
  }};
  const data=revision=>({catalog:{rules:[],label:revision},revision,changeRevision:revision,draft:null,writePending:false});
  vm.runInNewContext(fs.readFileSync('plugins/network-proxy/ui/view.js','utf8'),{
    document:{querySelector:s=>s==='#app'?root:{},activeElement:{}},
    SoDeckMotion:{observeMotion(){}},SoDeckDOM:{DomRegion:class{update(){}dispose(){}}},
    NetworkPresentation:{manager:ui=>{displayed=ui.catalog.label;return '';}},
    addEventListener:(k,fn)=>events.set(k,fn),sodeck:sdk,clearTimeout,setTimeout,
  });
  const send=(k,detail={})=>events.get('sodeck:'+k)({detail});
  const drain=()=>new Promise(resolve=>setImmediate(resolve));
  send('mount',{data:data('0'),visible:true,readOnly:true});
  send('viewChanged',{revision:'1'});await drain();assert.equal(reads.length,0);
  send('surfaceReady');await drain();assert.equal(reads.length,1);assert.equal(displayed,'1');
  send('viewChanged',{revision:'1'});await drain();assert.equal(reads.length,1);
  fields.get('compositionstart')();send('viewChanged',{revision:'2'});await drain();assert.equal(reads.length,1);
  fields.get('compositionend')();await drain();assert.equal(reads.length,2);
  send('visibilityChanged',{visible:false});send('viewChanged',{revision:'3'});await drain();assert.equal(reads.length,2);
  send('visibilityChanged',{visible:true});await drain();assert.equal(reads.length,3);
  await send('flush',{id:'move',freeze:true});send('viewChanged',{revision:'4'});await drain();
  assert.deepEqual(flushes,[['move']]);assert.equal(reads.length,3);
  send('transferCancelled');await drain();assert.equal(reads.length,4);
  hold=true;send('viewChanged',{revision:'5'});send('viewChanged',{revision:'6'});assert.equal(reads.length,5);
  const complete=hold;hold=false;complete(data('5'));await drain();assert.equal(reads.length,6);assert.equal(displayed,'6');
  hold=true;send('viewChanged',{revision:'7'});send('unmount');hold(data('7'));await drain();assert.equal(displayed,'6');
});
