import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';

const deferred=()=>{let resolve,reject;const promise=new Promise((a,b)=>{resolve=a;reject=b;});return {promise,resolve,reject};};
function surface(request){
  const events=new EventTarget(),document=new EventTarget(),calls=[];
  document.hasFocus=()=>true;
  const runtime={document,TextEncoder,addEventListener:events.addEventListener.bind(events),dispatchEvent:events.dispatchEvent.bind(events),sodeck:{interaction(){},request:async(method,params)=>{calls.push(params);return request(params);}}};
  runtime.window=runtime;
  vm.runInNewContext(fs.readFileSync('packages/plugin-sdk/src/clipboard.js','utf8'),runtime);
  const send=(type,detail={})=>events.dispatchEvent(new CustomEvent(type.startsWith('sodeck:')?type:'sodeck:'+type,{detail}));
  send('mount',{surfaceId:'A',visible:true});
  return {clipboard:runtime.sodeckClipboard,calls,send,blur:()=>events.dispatchEvent(new Event('blur')),document};
}

test('clipboard SDK cancels a late read across blur, hide, context, freeze and remount',async()=>{
  for(const change of ['blur','hidden','context','freeze','remount','unmount']){
    const wait=deferred(),s=surface(()=>wait.promise),pending=s.clipboard.readText();
    if(change==='blur')s.blur();
    if(change==='hidden'){s.send('visibilityChanged',{visible:false});s.send('visibilityChanged',{visible:true});}
    if(change==='context')s.send('contextChanged');
    if(change==='freeze'){s.send('flush',{freeze:true});s.send('transferCancelled');}
    if(change==='remount')s.send('mount',{surfaceId:'B',visible:true});
    if(change==='unmount')s.send('unmount');
    wait.resolve({id:'old',length:4});
    assert.equal(await pending,null,change);
    assert.equal(s.calls.length,1,'A cancelled read must not send another chunk');
  }
});
test('clipboard SDK never commits a write cancelled while a chunk is in flight',async()=>{
  const wait=deferred(),s=surface(p=>p.op==='beginWrite'?{id:'write'}:wait.promise);
  const pending=s.clipboard.writeText('value');
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(s.calls.at(-1).op,'writeChunk');
  s.blur();wait.resolve({});
  assert.equal(await pending,false);
  assert(!s.calls.some(p=>p.op==='commitWrite'));
});
test('clipboard SDK checks caller validity before reading and preserves genuine system errors',async()=>{
  const s=surface(()=>{throw new Error('clipboard busy');});
  assert.equal(await s.clipboard.readText(()=>false),null);assert.equal(s.calls.length,0);
  await assert.rejects(s.clipboard.readText(),/clipboard busy/);
  const wait=deferred(),cancelled=surface(()=>wait.promise),pending=cancelled.clipboard.readText();
  cancelled.blur();wait.reject(new Error('late failure'));
  assert.equal(await pending,null);
});
test('ordinary input, theme changes and non-freezing flushes keep a clipboard operation alive',async()=>{
  const wait=deferred(),s=surface(p=>p.op==='read'?wait.promise:{text:'data'});
  const pending=s.clipboard.readText();
  s.document.dispatchEvent(new Event('keydown'));s.document.dispatchEvent(new Event('pointerdown'));
  s.send('themeChanged');s.send('flush',{freeze:false});
  wait.resolve({id:'read',length:4});assert.equal(await pending,'data');
  const copied=surface(()=>({id:'write'}));assert.equal(await copied.clipboard.writeText(''),true);
  assert.deepEqual(copied.calls.map(p=>p.op),['beginWrite','commitWrite'],'Empty text must still clear the clipboard');
});
