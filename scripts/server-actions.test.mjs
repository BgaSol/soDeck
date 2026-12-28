import {acceptLocale} from '../src/localization.ts';
acceptLocale({preference:'zh-CN',language:'zh-CN',revision:'1'});
import test from 'node:test';
import assert from 'node:assert/strict';
import {connectionTree,filterTree,pathKey,routeTo,targetPath} from '../src/connection-tree.ts';
import {commandKey,serverActions} from '../src/server-actions.ts';
import {connectionSummary, questionStatus} from '../src/connection-presentation.ts';
import {newViaDraft,toInput} from '../src/server-api.ts';

const ssh=(id,route=[],tagIds=[])=>({id,protocol:'ssh',name:id,host:`${id}.internal`,port:22,username:'ops',tagIds,route,authentication:{type:'password',hasSavedSecret:true,hasSessionSecret:false}});
const hop=id=>({id:'old-step',kind:'ssh',serverId:id});
const proxy=id=>({id:'old-proxy-step',kind:'socks5',proxyId:id});
const catalog=()=>({servers:[ssh('A'),ssh('B',[hop('A')],['prod']),ssh('C',[proxy('P'),hop('A')])],proxies:[{id:'P',protocol:'socks5',name:'P',host:'proxy',port:1080,authentication:{type:'none'}}],tags:[{id:'prod',name:'生产'}]});
test('connection questions use the current hop and identify the answering window',()=>{
  const question={kind:'hostKey',id:'q1',nodeIndex:1,name:'跳板',endpoint:'jump:22',previousFingerprint:'SHA256:old'};
  const view={state:'connecting',windowId:'main',nodeIndex:1,nodeCount:3,stage:'sshHandshake',endpoint:'target:22',question};
  assert.equal(connectionSummary(view,'main'),'第 2 / 3 站 · 核对新指纹 · 跳板 · jump:22');
  assert.match(connectionSummary(view,'secondary'),/请在主窗口确认/);
  assert.equal(questionStatus({...question,previousFingerprint:null}),'确认主机身份');
  assert.equal(connectionSummary({...view,question:{kind:'targetChange'}}),'确认重连目标');
  assert.equal(connectionSummary({...view,question:null},'secondary'),'第 2 / 3 站 · SSH 握手与主机检查');
  const failed={...view,question:null,state:'failed',error:{stage:'sshHandshake',message:'连接中断'}};
  assert.equal(connectionSummary(failed),'第 2 / 3 站 · SSH 握手与主机检查失败：连接中断');
  assert.match(connectionSummary({...failed,nodeIndex:2}),/target:22/);
  assert.equal(connectionSummary({...failed,lastDisconnection:{summary:'超时'}}),'已断开 · 超时 · 第 2 / 3 站 · 本次重连失败：连接中断');
});
test('filtering keeps the canonical role and occurrence while inheriting only the clicked prefix',()=>{
  const c=catalog(),full=connectionTree(c),view=filterTree(full,c,{query:'',tags:['prod']}),a=targetPath(c.servers[0]);
  assert.equal(view.index.get(a).target,true);assert.equal(view.index.get(a).children[0].target,true);
  const other=pathKey([['socks5','P'],['ssh','A']]);
  assert.equal(full.index.get(other).target,false);
  assert.deepEqual(routeTo(full,a).map(s=>s.kind==='ssh'?s.serverId:s.proxyId),['A']);
  assert.deepEqual(routeTo(full,other).map(s=>s.kind==='ssh'?s.serverId:s.proxyId),['P','A']);
  c.servers[0].route=[proxy('P')];
  assert.deepEqual(routeTo(connectionTree(c),other).map(s=>s.kind==='ssh'?s.serverId:s.proxyId),['P','A'],'A own route is not recursively inserted');
  assert.throws(()=>routeTo(full,'missing'),/位置已变化/);
});
test('new via drafts inherit references and filter tags without source credentials or shared step objects',()=>{
  const c=catalog(),tree=connectionTree(c),route=routeTo(tree,targetPath(c.servers[2])),draft=newViaDraft(route,['prod']);
  assert.equal(draft.id,null);assert.equal(draft.host,'');assert.equal(draft.username,'');assert.equal(draft.password,'');assert.equal(draft.privateKeyPath,'');assert.equal(draft.copySource,undefined);
  assert.equal(draft.routed,true);assert.deepEqual(draft.tagIds,['prod']);assert.equal(new Set(draft.route.map(r=>r.id)).size,3);
  draft.route[0].proxyId='changed';assert.equal(route[0].proxyId,'P');
  assert.equal(toInput(draft,false).copyFromId,undefined);assert(draft.route.every(r=>r.id));assert(toInput(draft,false).route.every(r=>r.id===''));
});
test('actions share role, live attempt identity and directory availability rules',()=>{
  const c=catalog(),tree=connectionTree(c),node=tree.index.get(targetPath(c.servers[0]));
  const actions=(state,question=null,error='',windowId='main')=>serverActions(node,tree,state?{serverId:'A',attemptId:'attempt-1',state,question,windowId}:undefined,error);
  assert.equal(actions()[0].command.kind,'connect');assert.equal(actions('failed')[0].label,'重新连接');
  assert.equal(actions('connected',null,'offline')[0].command.kind,'focus');assert(!actions('connected',null,'offline')[0].disabled);
  assert.equal(actions('connecting',{id:'question-1'})[0].command.question,'question-1');
  assert.equal(actions('connecting')[0].command.attempt,'attempt-1');assert.match(actions('connecting').at(-1).disabled,/取消/);
  for(const question of [null,{kind:'hostKey',id:'question-2'}]){
    const foreign=actions('connecting',question,'','secondary');
    assert(!foreign.some(a=>a.group==='connection'),'Only the initiating window may answer or cancel an attempt');
    assert(foreign.some(a=>a.command.kind==='edit'),'Unrelated catalog actions remain available');
  }
  assert.equal(actions(undefined,null,'offline')[0].disabled,'offline');
  const middle=tree.index.get(pathKey([['socks5','P'],['ssh','A']]));
  assert.equal(serverActions(middle,tree,undefined)[0].command.kind,'locate-target');
  const p=tree.index.get(pathKey([['socks5','P']]));assert.equal(serverActions(p,tree,undefined)[0].command.kind,'new-via');
  assert(!serverActions(p,tree,undefined).some(a=>['connect','cancel-attempt','collapse'].includes(a.command.kind)));
  const missing=structuredClone(c);missing.proxies=[];const broken=connectionTree(missing);
  assert.match(serverActions(broken.index.get(middle.key),broken,undefined).find(a=>a.command.kind==='new-via').disabled,/不存在/);
});

test('command identity includes the original question, path and disconnection generation',()=>{
  const question={kind:'continue-attempt',attempt:'a',question:'q1'};
  assert.notEqual(commandKey(question),commandKey({...question,question:'q2'}));
  const command={kind:'disconnection',id:'A',path:'ssh:A',context:{workspaceId:'w',serverId:'A',connectionId:'c',generation:1}};
  assert.equal(commandKey(command),commandKey(structuredClone(command)));
  assert.notEqual(commandKey(command),commandKey({...command,path:'proxy/ssh:A'}));
  assert.notEqual(commandKey(command),commandKey({...command,context:{...command.context,generation:2}}));
});
