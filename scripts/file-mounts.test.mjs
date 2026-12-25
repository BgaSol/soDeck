import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';
import {test} from 'node:test';

const script = name => fs.readFileSync('plugins/files/ui/' + name + '.js', 'utf8');
const source = (viewId = 'a', pluginInstanceId = 'status') => ({kind:'plugin',pluginId:'system-status',pluginInstanceId,viewId});
const scan = (producer = source(), fields = {}) => ({
  topic:'filesystem.mounts.v1',producer,key:'scan-status',
  value:{kind:'scanStatus',coverage:'complete',publishState:'synced',...fields}
});
const mount = (id = 'data', fields = {}, producer = source()) => ({
  topic:'filesystem.mounts.v1',producer,key:id,
  value:{kind:'mount',mountId:id,path:'/'+id,pathStyle:'posix',filesystemView:'session-default',observedAt:10000,staleAfterMs:60000,...fields}
});
const capacity = (fields = {}, producer = source()) => ({
  topic:'filesystem.capacity.v1',producer,key:'data',
  value:{mountId:'data',observedAt:10000,staleAfterMs:120000,totalBytes:'1024',availableBytes:'256',...fields}
});
const settle = () => new Promise(resolve => setImmediate(resolve));

class Element {
  children = [];
  replacements = 0;
  append(child) {this.children.push(child);}
  replaceChildren(...children) {this.children=children;this.replacements++;}
  setAttribute(key,value) {this[key]=value;}
  remove() {this.removed=true;}
}

function fixture({visible=true,hold=false}={}) {
  let now=10000,id=0,active=0,peak=0;
  const timers=new Map(),listeners=new Map(),watches=[],paints=[],requests=[];
  const arm=(fn,delay,interval=false)=>{timers.set(++id,{at:now+delay,fn,interval,delay});return id;};
  const scope=vm.createContext({
    Date:{now:()=>now},document:{createElement:()=>new Element()},
    setInterval:(fn,ms)=>arm(fn,ms,true),clearInterval:id=>timers.delete(id),
    setTimeout:arm,clearTimeout:id=>timers.delete(id),
    addEventListener:(name,fn)=>listeners.set(name,fn),removeEventListener:name=>listeners.delete(name)
  });
  vm.runInContext(script('mounts').replaceAll('export function ','function '),scope);
  const client={
    watch(filter,send) {
      const watch={filter,send,valid:true,dispose(){this.valid=false;this.disposed=true;}};
      watches.push(watch);
      return watch;
    },
    dispose(){this.disposed=true;}
  };
  const tree={toolbar:new Element(),setMounts:display=>paints.push(display)};
  const ui=scope.connectMounts(tree,{visible},{client,data:async(action,location)=>{
    assert.equal(action,'resolveLocation');
    peak=Math.max(++active,peak);
    const gate=Promise.withResolvers();
    requests.push({...gate,location});
    try{return hold?await gate.promise:{path:location.path};}finally{active--;}
  }});
  return {
    ui,client,timers,watches,paints,requests,listenerCount:()=>listeners.size,peak:()=>peak,
    selector:tree.toolbar.children[0],
    row:path=>paints.at(-1)?.get(path??'/data'),
    emit:name=>listeners.get('sodeck:'+name)?.(),
    publish(records,scope={}) {watches.at(-1).send({scope:{state:'active',connected:true,...scope},records});},
    advance(ms,fire=true){
      const end=now+ms;let count=0;
      while(fire){
        const [key,timer]=[...timers].sort((a,b)=>a[1].at-b[1].at)[0]||[];
        if(!timer || timer.at>end)break;
        assert(++count<1000,'timer did not converge');
        now=timer.at;
        if(timer.interval)timer.at+=timer.delay;else timers.delete(key);
        timer.fn();
      }
      now=end;
    }
  };
}

test('five idle minutes and scan heartbeats never repaint file rows or recreate the source picker',async()=>{
  const f=fixture(),records=[scan(),mount('data',{staleAfterMs:600000}),capacity({staleAfterMs:600000})];
  f.publish(records);
  await settle();
  assert.match(f.row().label,/可用 256 B/);
  const paints=f.paints.length,options=f.selector.replacements;
  f.advance(300000);
  assert.equal(f.paints.length,paints);
  f.publish([scan(undefined,{observedAt:310000}),...records.slice(1)]);
  assert.equal(f.paints.length,paints);
  assert.equal(f.selector.replacements,options);
  assert.equal(f.requests.length,1);
  assert.equal(f.timers.size,1);
});

test('mount and capacity have independent inclusive fresh windows and only the nearest boundary is armed',async()=>{
  const f=fixture();
  f.publish([scan(),mount('data',{observedAt:15001,staleAfterMs:300}),capacity({observedAt:15002,staleAfterMs:100})]);
  await settle();
  assert.match(f.row().label,/已过期/);
  assert.equal(f.timers.size,1);
  f.advance(1);
  assert.doesNotMatch(f.row().label,/已过期|可用/);
  f.advance(1);
  assert.match(f.row().label,/可用 256 B/);
  f.advance(5100);
  assert.match(f.row().label,/可用 256 B/);
  f.advance(1);
  assert.match(f.row().detail,/容量已过期/);
  assert.doesNotMatch(f.row().label,/可用|已过期/);
  f.advance(198);
  assert.doesNotMatch(f.row().label,/已过期/);
  f.advance(1);
  assert.match(f.row().label,/已过期/);
  assert.equal(f.timers.size,0);
});

test('resuming after sleep recalculates the remaining time even with the same absolute expiry',async()=>{
  const f=fixture();
  f.publish([scan(),mount(),capacity()]);
  await settle();
  const count=f.paints.length;
  f.advance(50000,false);
  f.emit('resumed');
  assert.equal(f.timers.size,1);
  assert.equal([...f.timers.values()][0].delay,10001);
  assert.equal(f.paints.length,count);
  assert.equal(f.requests.length,1);
  f.ui.dispose();
});

test('hidden and frozen pages release only their watch, reject late deliveries and recover current time on activation',async()=>{
  const f=fixture({visible:false});
  assert.equal(f.watches.length,0);
  f.ui.lifecycle({visible:true});
  f.publish([scan(),mount(),capacity()]);
  await settle();
  assert.match(f.row().label,/可用/);
  f.ui.lifecycle({frozen:true});
  assert(f.watches[0].disposed);
  assert.equal(f.timers.size,0);
  f.ui.lifecycle({visible:false});
  f.ui.lifecycle({frozen:false});
  f.emit('resumed');
  assert.equal(f.watches.length,1);
  f.ui.lifecycle({visible:true});
  f.ui.lifecycle({visible:true});
  assert.equal(f.watches.length,2);
  f.watches[0].send({scope:{connected:true,state:'active'},records:[scan(),mount('stale')]});
  f.publish([scan(),mount(),capacity()]);
  await settle();
  assert.deepEqual(f.requests.map(q=>q.location.path),['/data','/data']);
  f.advance(60001,false);
  f.emit('resumed');
  assert.match(f.row().label,/已过期/);
  assert.doesNotMatch(f.row().label,/可用/);
  f.watches.at(-1).valid=false;
  f.emit('resumed');
  assert.equal(f.row(),undefined);
  f.ui.dispose();
  assert.equal(f.listenerCount(),0);
  assert.equal(f.timers.size,0);
  assert(f.client.disposed && f.selector.removed);
});

test('a disconnected scope retains mapped rows as expired and never resolves new locations',async()=>{
  const f=fixture({hold:true});
  f.publish([scan(),mount(),capacity()]);
  assert.equal(f.requests.length,1);
  f.requests[0].resolve({path:'/data'});
  await settle();
  assert(f.row('/data'));
  f.publish([scan(),mount(),capacity()],{connected:false,state:'disconnected'});
  await settle();
  assert.match(f.row('/data').label,/已过期/);
  const count=f.requests.length;
  f.publish([scan(),mount('new')],{connected:false,state:'disconnected'});
  assert.equal(f.requests.length,count);
  f.publish([scan(),mount('new')]);
  assert.equal(f.requests.length,count+1);
  f.ui.dispose();
});

test('only the selected instance supplies capacity, and replacement or withdrawal invalidates mapped paths',async()=>{
  const f=fixture(),other=source('b');
  const providers=[scan(),scan(other)];
  f.publish([...providers,mount(),mount('data',{},other),capacity({},other)]);
  assert.equal(f.requests.length,0);
  f.selector.value=f.selector.children[1].value;
  f.selector.onchange();
  await settle();
  assert.match(f.row().detail,/容量未知/);
  f.selector.value=f.selector.children[2].value;
  f.selector.onchange();
  await settle();
  assert.match(f.row().label,/可用/);
  const replacement=source('b','new-instance');
  f.publish([scan(replacement),mount('data',{path:'/new'},replacement),capacity({},other)]);
  await settle();
  assert.equal(f.row(),undefined);
  assert.match(f.row('/new').detail,/容量未知/);
  f.publish([scan(replacement),mount('data',{path:'/moved'},replacement)]);
  await settle();
  assert.equal(f.row('/new'),undefined);
  assert(f.row('/moved'));
  f.watches[0].send(null);
  assert.equal(f.row('/moved'),undefined);
  assert.equal(f.timers.size,0);
});

test('source changes, resets and disconnection drop queued resolutions and retain the two in-flight slots',async()=>{
  const f=fixture({hold:true});
  f.publish([scan(),mount('a'),mount('b'),mount('queued')]);
  assert.equal(f.requests.length,2);
  f.publish([scan(),mount('a',{path:'/replacement'})]);
  f.requests[0].resolve({path:'/stale'});
  await settle();
  assert.equal(f.row('/stale'),undefined);
  assert.equal(f.requests[2].location.path,'/replacement');
  f.watches[0].send(null);
  f.publish([scan(),mount('new')],{connected:false});
  f.requests[1].resolve({path:'/b'});
  f.requests[2].resolve({path:'/replacement'});
  await settle();
  assert.equal(f.requests.length,3);
  assert.equal(f.row('/replacement'),undefined);
  f.publish([scan(),mount('new')]);
  assert.equal(f.requests.length,4);
  f.ui.dispose();
  const count=f.paints.length;
  f.requests[3].resolve({path:'/new'});
  await settle();
  assert.equal(f.paints.length,count);
  assert.equal(f.peak(),2);
});

test('late resolve results from disconnected or frozen scopes cannot be reused after reconnect',async()=>{
  for (const inactive of [{connected:false,state:'disconnected'},{connected:true,state:'active',frozen:true}]) {
    const f=fixture({hold:true}), records=[scan(),mount(),capacity()];
    f.publish(records);
    assert.equal(f.requests.length,1);
    f.requests[0].resolve({path:'/data'});
    await settle();
    assert(f.row('/data'));

    f.publish(records,inactive);
    assert.match(f.row('/data').label,/已过期/);
    f.publish(records);
    assert.equal(f.requests.length,2);
    f.publish(records,inactive);
    f.publish(records);
    assert.equal(f.requests.length,3,'A reconnect starts a fresh resolve while the old one still occupies a slot');
    f.requests[1].resolve({path:'/stale-after-reconnect'});
    await settle();
    assert.equal(f.row('/stale-after-reconnect'),undefined);
    f.requests[2].resolve({path:'/fresh-after-reconnect'});
    await settle();
    assert(f.row('/fresh-after-reconnect'));
    assert.equal(f.peak(),2);
    f.ui.dispose();
  }
});

test('an in-flight resolution is ignored while disconnected, then requeued on the next active snapshot',async()=>{
  for(const inactive of [{connected:false,state:'disconnected'},{frozen:true,state:'frozen'}]){
    const f=fixture({hold:true}),records=[scan(),mount('a'),mount('b'),mount('queued')];
    f.publish(records);
    assert.equal(f.requests.length,2);
    f.publish(records,inactive);
    f.requests[0].resolve({path:'/discarded'});
    await settle();
    assert.equal(f.row('/discarded'),undefined);
    assert.equal(f.requests.length,2);
    f.publish(records);
    assert.equal(f.requests.length,3);
    f.requests[1].resolve({path:'/old-b'});
    await settle();
    assert.equal(f.row('/old-b'),undefined);
    assert.equal(f.peak(),2);
    f.ui.dispose();
  }
});

test('host disconnect drops the subscription and revalidates retained paths after reconnect',async()=>{
  const f=fixture({hold:true}),records=[scan(),mount(),capacity()];
  f.publish(records);
  f.requests[0].resolve({path:'/data'});
  await settle();
  f.ui.lifecycle({connected:false});
  assert(f.watches[0].disposed);
  assert.match(f.row().label,/已过期/);
  assert.equal(f.timers.size,0);
  f.ui.lifecycle({connected:true});
  f.publish(records);
  assert.equal(f.requests.length,2);
  assert.equal(f.row(),undefined);
  f.requests[1].resolve({path:'/data'});
  await settle();
  assert.match(f.row().label,/可用 256 B/);
  f.ui.dispose();
  assert.equal(f.row(),undefined);
});

test('malformed mount and capacity records are ignored without breaking valid records',async()=>{
  const f=fixture();
  f.publish([
    null,
    {topic:'filesystem.mounts.v1',producer:null,key:'bad',value:null},
    {topic:'filesystem.capacity.v1',producer:source(),key:'bad',value:null},
    mount('bad',{path:null}),mount('bad-id',{mountId:null}),mount('empty',{path:''}),
    scan(), mount(), capacity()
  ]);
  await settle();
  assert.equal(f.requests.length,1);
  assert(f.row('/data'));
  f.publish([
    {topic:'filesystem.mounts.v1',producer:source(),key:'bad-scan',value:null},
    {topic:'filesystem.mounts.v1',producer:source(),key:'bad-mount',value:'invalid'},
    {topic:'filesystem.capacity.v1',producer:source(),key:'bad-capacity',value:42},
    scan(), mount(), capacity()
  ]);
  await settle();
  assert(f.row('/data'));
});

test('multiple live instances claiming one provider do not mix old and new observations',async()=>{
  const f=fixture(),replacement=source('a','new');
  f.publish([scan(),mount(),capacity()]);
  await settle();
  assert(f.row());
  f.publish([scan(),scan(replacement),mount(),mount('data',{},replacement),capacity()]);
  assert.equal(f.row(),undefined);
  f.publish([scan(replacement),mount('data',{},replacement),capacity()]);
  await settle();
  assert.match(f.row().detail,/容量未知/);
  assert.equal(f.requests.length,2);
});
