import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {stripTypeScriptTypes} from 'node:module';

const {sameAction,projectTabs}=await import('data:text/javascript;base64,'+Buffer.from(stripTypeScriptTypes(fs.readFileSync('src/tab-navigation.ts','utf8'))).toString('base64'));
const context={workspaceId:'w',serverId:'s',connectionId:'c',generation:1};
const target={context,hostId:'h',groupId:'g'};

test('native JSON property order preserves an action but changed target identity does not',()=>{
  const original={kind:'page',target,viewId:'v'};
  const reordered={viewId:'v',target:{groupId:'g',hostId:'h',context:{generation:1,connectionId:'c',serverId:'s',workspaceId:'w'}},kind:'page'};
  assert(sameAction(original,reordered));
  for(const changed of [{...target,groupId:'other'},{...target,hostId:'other'},{...target,context:{...context,generation:2}}])assert(!sameAction(original,{kind:'page',target:changed,viewId:'v'}));
  assert(!sameAction(original,{kind:'page',target,viewId:'other'}));
  assert(!sameAction({kind:'create',target,actionKey:'terminal'},{kind:'create',target,actionKey:'other'}));
});

test('visible shell route determines management selection and keeps secondary window scope',()=>{
  const workspace={context,name:'生产 Web',endpoint:'ops@web:22',connected:true};
  const state={window:{id:'main',role:'main',activeWorkspace:'w'},workspaces:[workspace]};
  const pages={target,pages:[{id:'v'}],liveIds:['v','background']};
  const managing=projectTabs(state,true,true,pages);
  assert(managing.management);assert.equal(managing.pages.length,0);assert(managing.servers[0].selected);assert(!managing.servers[1].selected);
  const working=projectTabs(state,false,true,pages);
  assert.equal(working.pages.length,1);assert(working.servers[1].selected);assert.deepEqual(working.liveIds,['v','background']);
  const secondary=projectTabs({...state,window:{...state.window,id:'work',role:'secondary'}},false,true,pages);
  assert.equal(secondary.servers.length,1);assert.equal(secondary.servers[0].id,'w');
  assert(!projectTabs(undefined,false,true,{pages:[]}).enabled);
});
