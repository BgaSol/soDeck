import assert from 'node:assert/strict';import {createDockerLogFixture} from './docker-logs-fixture.mjs';import {until} from './docker-process.mjs';
const fixture=await createDockerLogFixture();let sequence=0;
const intent=(action,params={})=>fixture.event({action,requestId:'logs-test-'+(++sequence),intentSequence:String(sequence),...params});
const status=()=>fixture.read({op:'status'}),settled=()=>until(status,s=>s.ready&&!s.loading&&!s.active);
const rows=async()=>{const state=await status(),rows=[];while(rows.length<state.total){const page=await fixture.read({op:'window',revision:state.revision,start:rows.length,count:200});assert(Buffer.byteLength(JSON.stringify(page))<24*1024);rows.push(...page.rows);if(!page.rows.length)throw Error('Empty projection page');}return rows;};
try{
  await intent('logs.open',{range:{kind:'latest'}});let state=await until(status,s=>s.windowTotal===1000&&!s.active);assert.equal(state.error,null);assert(Date.parse(state.last)<fixture.engineNow-2*86400000,'latest tail includes sparse old output');assert(fixture.calls.some(c=>c.method==='session.process.start'&&JSON.parse(c.command).includes('--follow')));
  const latest=state;
  const range={kind:'custom',from:Math.floor(fixture.origin/1000)-1,to:Math.floor(fixture.origin/1000)+99};
  await intent('logs.search',{range,conditions:{query:'historic-needle'}});
  state=await settled();
  assert.equal(state.coverage.state,'complete');
  assert.equal(state.hasPrevious,true);
  await fixture.event({action:'logs.previous'});
  state=await settled();
  for(const key of ['mode','selection','coverage','conditions','windowTotal','first','last'])
    assert.deepEqual(state[key],latest[key],'previous restores '+key);
  assert.equal(state.hasPrevious,false);
  await assert.rejects(fixture.event({action:'logs.export.begin',revision:latest.revision,header:'expired'}));
  const frozenPrevious=await fixture.event({action:'logs.export.begin',revision:state.revision,header:'previous'});
  const header=Buffer.from((await fixture.read({op:'export',token:frozenPrevious.token,offset:0})).dataBase64,'base64').toString().split('\n\n')[0];
  assert(header.includes(latest.selection.to)&&!header.includes('historic-needle'));
  await fixture.event({action:'logs.export.end',token:frozenPrevious.token});
  await fixture.event({action:'logs.latest'});
  state=await until(status,s=>s.receiving&&s.following&&!s.active);
  fixture.observe=true;await until(status,s=>s.error?.includes('fixture transient observation failure'));await until(status,s=>s.error===null&&s.receiving);
  await fixture.event({action:'logs.hold',revision:state.revision});await new Promise(r=>setTimeout(r,150));fixture.append('INFO incoming',10010);state=await until(status,s=>s.newCount===10010,15000);assert.equal(state.windowTotal,1000);assert.equal((await rows()).at(-1).text.includes('2999'),true);
  await fixture.event({action:'logs.latest'});await until(status,s=>s.following&&s.windowTotal===10000);state=await status();await fixture.event({action:'logs.hold',revision:state.revision});await until(status,s=>!s.following);
  // Start a new historical tail to verify actual-boundary backfill and source times.
  await intent('logs.open',{range:{kind:'custom',from:Math.floor(fixture.origin/1000)-1,to:Math.floor((fixture.origin+3000000)/1000)+1}});await settled();const before=(await rows())[0];await intent('logs.earlier');state=await settled();assert.equal(state.error,null);assert.equal(state.windowTotal,2000);assert((await rows()).some(r=>r.id===before.id),'same boundary records retain their local identity');
  const original=state;
  fixture.fail=true;await intent('logs.open',{range:{kind:'recent',seconds:3600}});state=await settled();assert(state.error);assert.equal(state.windowTotal,2000,'failed replacement keeps old reading');assert.deepEqual(state.selection,original.selection);assert.deepEqual(state.coverage,original.coverage);
  await fixture.event({action:'logs.query',conditions:{query:'historic-needle',levels:[],sources:[],only:true}});await until(status,s=>s.matches===0);
  await intent('logs.search',{range:{kind:'custom',from:Math.floor(fixture.origin/1000)-1,to:Math.floor((fixture.origin+3000000)/1000)+1},conditions:{query:'historic-needle',levels:[],sources:[],only:true}});state=await settled();assert.equal(state.error,null);assert.equal(state.coverage.state,'complete');assert.equal(state.matches,1);assert((await rows()).some(r=>r.text.includes('historic-needle')));assert(state.windowTotal<=21);
  const frozen=await fixture.event({action:'logs.export.begin',header:'test',context:true});let offset=0,blocks=[];do{const page=await fixture.read({op:'export',token:frozen.token,offset});blocks.push(Buffer.from(page.dataBase64,'base64'));assert(page.nextOffset>offset);offset=page.nextOffset;}while(offset<frozen.length);assert(Buffer.concat(blocks).toString().includes('historic-needle'));await fixture.event({action:'logs.export.end',token:frozen.token});
  fixture.observe=true;await intent('logs.open',{range:{kind:'latest'}});state=await settled();assert.equal(state.error,null,'transient read failure recovers rather than inventing finished');
  fixture.hold=true;await intent('logs.search',{range:{kind:'recent',seconds:3600},conditions:{query:'missing',levels:[],sources:[],only:true}});await until(status,s=>s.active);await fixture.event({action:'logs.stop'});state=await settled();assert.equal(state.coverage.state,'partial');fixture.hold=false;
  const requests=fixture.calls.length;await fixture.read({op:'status'});await fixture.read({op:'status'});assert.equal(fixture.calls.length,requests,'read-only local queries do not start remote work');
  // Latest on a stopped container has no live reader. Its metadata deadline
  // must still notice a restart and re-establish a single follow stream.
  Object.assign(fixture.inspect.State,{Status:'exited',Running:false,FinishedAt:new Date(fixture.engineNow-1000).toISOString()});
  await intent('logs.open',{range:{kind:'latest'}});
  state=await settled();assert.equal(state.source.status,'exited');assert.equal(state.receiving,false);
  const starts=()=>fixture.calls.filter(c=>c.method==='session.process.start'&&JSON.parse(c.command).includes('--follow')).length;
  const prior=starts(),observed=await fixture.read({op:'status'},true);
  Object.assign(fixture.inspect.State,{Status:'running',Running:true,StartedAt:new Date(fixture.engineNow).toISOString(),FinishedAt:'0001-01-01T00:00:00Z'});
  state=await until(status,s=>s.source?.status==='running'&&s.receiving);
  assert.equal(starts(),prior+1);
  await until(async()=>fixture.calls,calls=>calls.some(c=>c.method==='ui.changed'&&BigInt(c.revision)>BigInt(observed.changeRevision)));
  await fixture.event({action:'logs.stop',all:true});await until(status,s=>!s.loading&&!s.receiving);
  // Dispose with an active follow stream. Fixture.close waits for the actual
  // process release before shutting down the plugin.
  await intent('logs.open',{range:{kind:'latest'}});
  await until(status,s=>s.receiving);
  console.log('Actual Docker log session: sparse latest, fixed reading/count, boundary backfill, failed replacement, history search/context, frozen export, transient observation and cancel passed.');
}finally{await fixture.close();}
