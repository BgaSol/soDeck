import assert from 'node:assert/strict';
import fs from 'node:fs';
import {test} from 'node:test';
import {candidates,present,freshness} from '../plugins/docker/ui/port-presentation.js';
const fixture=JSON.parse(fs.readFileSync(new URL('./fixtures/docker-tunnel-candidates.json',import.meta.url),'utf8'));
for(const scenario of fixture.cases)test(scenario.name,()=>{
  const match=candidates(scenario.records,fixture.targets);
  assert.deepEqual(match.rows.map(r=>r.rule.id),scenario.expected);
  assert.equal(!!match.blocked,!!scenario.blocked);
  if(scenario.selected)assert.equal(present({targets:fixture.targets},scenario.records,scenario.selected,true,10000).selected?.rule.id,scenario.use);
});
test('only future and current observations have a next boundary',()=>{
  assert.deepEqual(freshness(4000,3999),{current:false,next:4000});
  assert.deepEqual(freshness(4000,4000),{current:true,next:19000});
  assert.deepEqual(freshness(4000,18999),{current:true,next:19000});
  assert.deepEqual(freshness(4000,19000),{current:false,next:Infinity});
  for(const value of [null,undefined,-1,NaN,'4000',Infinity,0.1])
    assert.deepEqual(freshness(value,5000),{current:false,next:Infinity});
});
test('a stale, foreign or replaced Run never supplies a copyable address',()=>{
  const running=fixture.cases[1].records;
  assert.equal(present({targets:fixture.targets},running,null,true,10000).canCopy,true);
  assert.equal(present({targets:fixture.targets},running,null,true,25000).canCopy,false);
  assert.equal(present({targets:fixture.targets},running,null,false,10000).canCopy,false);
  assert.equal(present({targets:fixture.targets},running,'deleted',true,10000).selectionLost,true);
  assert.equal(present({targets:fixture.targets},running,'deleted',true,10000).canCopy,false);
  const blocked=fixture.cases[4].records;
  assert.equal(present({targets:fixture.targets},blocked,'v6',true,10000).canCopy,true);
});
