import assert from 'node:assert/strict';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import {pluginPeer} from '../../../scripts/plugin-peer.mjs';
import {until} from '../../../scripts/docker-process.mjs';

const executable=process.env.SODECK_TEST_NETWORK_EXECUTABLE;
if(!executable)throw new Error('Set SODECK_TEST_NETWORK_EXECUTABLE to the native network plugin executable');
const directory=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-network-localization-'));
const context={workspaceId:'localization',serverId:'server',connectionId:'connection',generation:1};
let reply=[5,3,0,1],closed=false,revision=1;
const sockets=new Set();
const listener=net.createServer(socket=>{
 sockets.add(socket);socket.on('close',()=>sockets.delete(socket));socket.on('error',()=>{});
 socket.once('data',greeting=>{assert.deepEqual([...greeting],[5,1,0]);socket.write(Buffer.from([5,0]));socket.once('data',()=>socket.end(Buffer.from(reply)));});
});
await new Promise(resolve=>listener.listen(0,'127.0.0.1',resolve));
const snapshot=()=>({state:'observed',listenerId:'listener',cleanupComplete:closed,snapshot:{state:closed?'closed':'running',cleanupComplete:closed,address:{host:'127.0.0.1',port:listener.address()?.port},clients:[]}});
const peer=pluginPeer(executable,async method=>{
 if(['logging.write','messages.publish'].includes(method))return {};
 if(method==='state.put')return {revision:'1'};
 if(method==='state.get')return {record:{revision:'0',present:false}};
 if(method==='state.remove')return {};
 if(method==='net.poll')return {items:[]};
 if(['net.listener.create','net.listener.lookup'].includes(method))return snapshot();
 if(method==='net.listener.cancel'){closed=true;return snapshot();}
 if(method==='net.listener.release')return {released:true};
 throw new Error('Unexpected localization RPC: '+method);
});
const request=(method,extra={})=>peer.request(method,{viewId:'manager',context,...extra});
const event=data=>request('ui.event',{data});
const catalog=()=>request('ui.getView').then(value=>value.data.catalog);
const language=language=>peer.request('locale.changed',{preference:language,language,revision:String(++revision)});
async function check(target){
 await event({action:'check',id:'rule',target});
 return until(()=>catalog().then(value=>value.checks.rule),value=>value?.checking===false);
}
try{
 await peer.initialize({dataDirectory:directory,locale:{preference:'en',language:'en',revision:'1'}});
 await request('ui.createView',{viewType:'manager'});
 const rule={id:'rule',revision:0,serverId:'server',name:'literal 中文 rule',type:'socks5',bind:{host:'127.0.0.1',port:0}};
 const edit=await event({action:'edit.begin',rule});await event({action:'draft',rule,draftRevision:edit.data.draftRevision});await event({action:'save'});await event({action:'start',id:'rule'});
 await until(catalog,value=>value.rules[0]?.run?.snapshot.state==='running');
 for(const [locale,host,port,network]of [
  ['en','Enter the host to check','Enter the port to check','The SOCKS5 proxy cannot reach the target network'],
  ['zh-CN','请输入检查目标主机','请输入检查目标端口','SOCKS5 代理无法到达目标网络'],
 ]){
  await language(locale);
  const missingHost=await check({host:'',port:80});assert.equal(missingHost.failure.message,host);assert.equal(missingHost.failure.diagnostic,null);assert.equal(missingHost.failure.code,'protocolError');assert.equal(missingHost.failure.stage,'negotiation');
  const missingPort=await check({host:'probe',port:0});assert.equal(missingPort.failure.message,port);assert.equal(missingPort.failure.diagnostic,null);
  const denied=await check({host:'probe',port:80});assert.equal(denied.failure.message,network);assert.equal(denied.failure.code,'targetConnectFailed');assert.equal(denied.failure.stage,'check');assert.equal(denied.failure.diagnostic,'SOCKS5 REP 3');assert.match(denied.failure.hint,locale==='en'?/^Check the proxy policy/:/^请检查代理策略/);
  await language(locale==='en'?'zh-CN':'en');assert.deepEqual((await catalog()).checks.rule,denied,'Completed results are recorded facts');
 }
 reply=[4,0,0,1];const malformed=await check({host:'probe',port:80});assert.equal(malformed.failure.message,'The SOCKS5 proxy response is invalid');assert.equal(malformed.failure.diagnostic,null);
 assert.equal((await catalog()).rules[0].rule.name,'literal 中文 rule');
 await request('ui.disposeView');await until(async()=>closed,Boolean);await peer.close();
 console.log('Network localization process: exact host/port/SOCKS causes, bilingual hints, code/stage/raw diagnostics, unchanged history/name and clean shutdown passed.');
}finally{
 if(peer.child.exitCode===null)await peer.kill();
 for(const socket of sockets)socket.destroy();
 if(listener.listening)await new Promise(resolve=>listener.close(resolve));
 assert.equal(path.dirname(directory),os.tmpdir());assert(path.basename(directory).startsWith('sodeck-network-localization-'));fs.rmSync(directory,{recursive:true,force:true});
}
