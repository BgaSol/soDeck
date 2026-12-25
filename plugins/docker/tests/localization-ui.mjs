import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {createServer} from 'node:http';
import {chromium} from 'playwright';
import {packageSdkAssets} from '../../../scripts/plugin-sdk-assets.mjs';
import {packageLocalizationAssets} from '../../../scripts/plugin-localization-assets.mjs';
import {packageMenuAssets} from '../../../scripts/plugin-menu-assets.mjs';
import {packageDomAssets} from '../../../scripts/plugin-dom-assets.mjs';
import {packageStyles} from '../../../packages/ui/package.mjs';

const temporary=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-plugin-languages-'));
const plugins=['system-status','docker','mcp'];
const now=Date.now(), context={workspaceId:'workspace',serverId:'server',connectionId:'connection',generation:1};
const status={revision:'1',dataRevision:'1',context,connected:true,paused:false,family:'Linux',intervalSeconds:5,navigation:{},
 filesystemSummary:{primary:0,auxiliary:0,system:0,warnings:0},
 data:{identity:{hostname:'刷新 <server>',system:'Linux',architecture:'x86_64',cores:1},cpu:{value:2},memory:{value:3,total:'1024',available:'512'},uptime:{seconds:100}},
 network:{},disk:{},groups:['identity','dynamic','topology','capacity','uptime'].map(name=>({name,observedAt:now,staleAfterMs:120000}))};
const docker={kind:'browser',changeRevision:'1',revision:'1',scopeEpoch:1,context,state:'ready',engine:{id:'engine',version:'27.0',os:'linux'},endpoint:'unix:///var/run/docker.sock',navigation:{schemaVersion:3,expandedKeys:['engine'],offset:0},tree:{nodes:[{key:'container:one',type:'resource',resource:{kind:'container',id:'one'},depth:0,label:'刷新 <container>',meta:'user supplied',status:'running'}],offset:0,total:1},connection:{config:{mode:'manual',endpoint:'unix:///var/run/docker.sock'}}};
const task={runId:'run',targetId:'target',taskId:'task',requestId:'request',kind:'exec',revision:'1',native:{state:'running'},evidence:{state:'collecting'},done:false,createdAt:now,input:{command:'printf "刷新 <img src=x>"'},outputInfo:{savedBytes:'0'}};
const mcp={revision:'1',changeRevision:'1',runId:'run',targetId:'target',service:'ready',endpoint:'http://127.0.0.1:19846/mcp',target:{availability:'ready',targetSource:'current',descriptor:{name:'刷新 <server>',endpoint:'192.0.2.1:22',username:'ops'}},tasks:[task],recordCount:1,evidenceDirectory:'/tmp/刷新'};
let currentPlugin;
const requests=[];
for(const plugin of plugins){
 const output=path.join(temporary,plugin);fs.mkdirSync(output);
 fs.cpSync(`plugins/${plugin}/ui`,path.join(output,'ui'),{recursive:true});
 packageSdkAssets(output);packageStyles(output);await packageMenuAssets(output);
 packageLocalizationAssets(`plugins/${plugin}`,output);
 if(plugin==='docker')await packageDomAssets(output);
}
const server=createServer((request,response)=>{
 if(request.url==='/'){response.setHeader('Content-Type','text/html');response.end('<!doctype html><meta charset="utf-8"><style>body{margin:0}iframe{width:100vw;height:100vh;border:0}</style><iframe src="/'+currentPlugin+'/ui/index.html"></iframe>');return;}
 const file=path.resolve(temporary,'.'+decodeURIComponent(request.url.split('?')[0]));
 if(!file.startsWith(temporary+path.sep)||!fs.existsSync(file)){response.writeHead(404);response.end();return;}
 response.setHeader('Content-Type',{'.js':'text/javascript','.html':'text/html','.css':'text/css'}[path.extname(file)]||'application/octet-stream');response.end(fs.readFileSync(file));
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const browser=await chromium.launch({headless:true});
try{
 for(const plugin of plugins){
  currentPlugin=plugin;
  const page=await browser.newPage({viewport:{width:720,height:600},reducedMotion:'reduce'}),errors=[];page.on('pageerror',error=>errors.push(error.message));
  await page.exposeFunction('pluginRequest',async(method,params)=>{
   requests.push({plugin,method,params});
   if(method==='settings')return {pageId:'connection',definitionToken:'unchanged',revision:'1',values:{port:19846}};
   if(plugin==='system-status'){
    if(method!=='read')return {};
    const {revision}=status;
    if(params.action==='snapshot')return {...status,changeRevision:revision};
    assert.equal(params.expectedRevision,revision);
    if(params.action==='list')return {revision,items:[],offset:0,total:0,nextOffset:null,listRevision:'1'};
    if(params.action==='history')return {revision,points:[]};
    throw new Error('Unexpected status query');
   }
   if(plugin==='docker')return structuredClone(docker);
   if(params.action==='snapshot')return structuredClone(mcp);
   if(params.action==='task')return {...structuredClone(task),output:{stdout:'刷新 <img src=x>',savedBytes:'0',nextCursor:'0'}};
   if(params.action==='config')return {config:'{"server":"刷新"}',token:'token'};
   return {};
  });
  await page.addInitScript(({plugin,data,context})=>{
   if(window!==window.top)return;
   window.post=(type,rest={})=>document.querySelector('iframe').contentWindow.postMessage({channel:'sodeck-ui-v2',surfaceId:'surface',type,...rest},location.origin);
   addEventListener('message',async event=>{
    const message=event.data;if(message.channel!=='sodeck-ui-v2')return;
    if(message.type==='ready')window.post('mount',{viewId:'view',viewType:plugin==='docker'?'browser':plugin==='mcp'?'status':'overview',data,context,connected:true,visible:true,readOnly:false,tokens:{},capabilities:{viewRead:true,viewChanged:true},locale:{preference:'en',language:'en',revision:'1'}});
    if(message.type==='prepared')window.post('surfaceReady');
    if(message.type==='request'){try{window.post('response',{id:message.id,data:await window.pluginRequest(message.method,message.params)});}catch(error){window.post('response',{id:message.id,error:{code:-32000,message:error.message}});}}
   });
  // The hostname must come from the first complete read, not the mount preview.
  },{plugin,data:{'system-status':undefined,docker,mcp}[plugin],context});
  await page.goto('http://127.0.0.1:'+server.address().port);
  const frame=page.frames().find(value=>value.parentFrame());
  await frame.waitForFunction(()=>globalThis.sodeck?.locale?.language==='en');
  await frame.getByRole('button',{name:'Refresh',exact:true}).waitFor();
  if(plugin==='system-status'){
   await frame.locator('#host-name').filter({hasText:'刷新 <server>'}).waitFor();
   assert.equal(await frame.locator('#host-cores').textContent(),'1 core');
  }
  if(plugin==='mcp')await frame.locator('#task-count').filter({hasText:'1 operation'}).waitFor();
  const field=plugin==='docker'?frame.locator('#query'):plugin==='mcp'?frame.locator('#port'):null;
  if(field){await field.evaluate(node=>{window.originalField=node;node.value='19888';node.dataset.kept='yes';});}
  await page.evaluate(()=>window.post('localeChanged',{locale:{preference:'zh-CN',language:'zh-CN',revision:'2'}}));
  await frame.getByRole('button',{name:'刷新',exact:true}).waitFor();
  if(field)assert(await field.evaluate(node=>node===window.originalField&&node.dataset.kept==='yes'&&node.value==='19888'),'Language changes keep the existing input and its unsaved value');
  await page.evaluate(()=>window.post('localeChanged',{locale:{preference:'en',language:'en',revision:'3'}}));
  await frame.getByRole('button',{name:'Refresh',exact:true}).waitFor();
  await page.evaluate(()=>window.post('localeChanged',{locale:{preference:'zh-CN',language:'zh-CN',revision:'2'}}));
  assert.equal(await frame.locator('html').getAttribute('lang'),'en','Older language revisions are ignored');
  if(plugin==='system-status')assert.equal(await frame.locator('#host-name').textContent(),'刷新 <server>');
  if(plugin==='docker')assert.equal(await frame.locator('.tree-label').textContent(),'刷新 <container>');
  assert.deepEqual(errors,[]);
  await page.close();
 }
 console.log('System status, Docker and MCP: real SDK language changes, 1-item English counts, stable inputs, source data and stale revisions passed.');
}finally{
 await browser.close();await new Promise(resolve=>server.close(resolve));
 if(path.dirname(temporary)!==os.tmpdir()||!path.basename(temporary).startsWith('sodeck-plugin-languages-'))throw Error('Unexpected temporary path');
 fs.rmSync(temporary,{recursive:true,force:true});
}
