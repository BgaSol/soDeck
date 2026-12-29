// Windows WebView2 with an actual file plugin archive and isolated SSH/app data.
import assert from 'node:assert/strict';
import fs from 'node:fs';import os from 'node:os';import path from 'node:path';import net from 'node:net';import http from 'node:http';
import {spawn,spawnSync} from 'node:child_process';import {setTimeout as delay} from 'node:timers/promises';import {chromium} from 'playwright';
import {fileDocument} from './file-editor-fixture.mjs';
assert.equal(process.platform,'win32','Native editor harness requires WebView2');
const reportDir='artifacts/files-ui';
const failureFile=path.join(reportDir,'native-editor-failure.json');
const standardUser=process.argv[3]==='--standard-user';
if(!standardUser){
 fs.mkdirSync(reportDir,{recursive:true});
 for(const file of ['native-editor.json','native-editor-failure.json','editor-native.png'])fs.rmSync(path.join(reportDir,file),{force:true});
}
// WebView2 150+ ignores debugger switches from the environment of an
// elevated host. Only lower the test driver and its app, not the SSH daemon.
if(process.env.SODECK_EDITOR_STANDARD_USER==='true'){
 const result=path.join(path.dirname(process.env.SODECK_TEST_SSH_CONFIG),'editor-exit');
 if(standardUser){
  process.on('exit',code=>fs.writeFileSync(result,String(code),{flag:'wx'}));
 }else{
  assert(!fs.existsSync(result));
  const command=process.argv.map(arg=>`"${arg}"`).join(' ')+' --standard-user';
  const started=spawnSync('runas.exe',['/trustlevel:0x20000',command],{windowsHide:true,timeout:10000});
  assert.equal(started.status,0,'Could not launch standard-user editor verification');
  // runas returns before its child. Keep the isolated SSH fixture alive.
  const deadline=Date.now()+180000;
  let code='';
  while(!code){
   assert(Date.now()<deadline,'Editor driver did not report its exit');
   if(fs.existsSync(result))code=fs.readFileSync(result,'utf8');
   if(!code)await delay(100);
  }
  if(code!=='0'&&fs.existsSync(failureFile))console.error(fs.readFileSync(failureFile,'utf8'));
  assert.equal(code,'0','Standard-user editor verification failed');
  process.exit(0);
 }
}
const executable=process.argv[2],plugin=process.env.SODECK_TEST_FILES_PLUGIN;
assert(executable&&fs.existsSync(executable));assert(plugin&&fs.existsSync(path.join(plugin,'plugin.json')));
const ssh=JSON.parse(fs.readFileSync(process.env.SODECK_TEST_SSH_CONFIG,'utf8'));
const directory=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-file-editor-native-'));
fs.writeFileSync(path.join(directory,'plugins.json'),JSON.stringify([{directory:path.resolve(plugin),manifest:JSON.parse(fs.readFileSync(path.join(plugin,'plugin.json'),'utf8')),enabled:true}]));
fs.writeFileSync(path.join(directory,'preferences.json'),JSON.stringify({theme:'system',language:'zh-CN',closeBehavior:'exit',backgroundCloseExplained:true}));
const started=Date.now();
let stage='launch',child,browser,page,spawnError;const errors=[];let probeError='';
const until=async(fn,message='Native editor condition timed out')=>{const deadline=Date.now()+25000;while(!await fn()){assert(Date.now()<deadline,typeof message==='function'?message():message);await delay(50);}};
const debuggerReady=port=>new Promise(resolve=>{const request=http.get({hostname:'127.0.0.1',port,path:'/json/version',agent:false,timeout:300},response=>{probeError=`HTTP ${response.statusCode}`;response.resume();resolve(response.statusCode===200);});request.on('timeout',()=>request.destroy(new Error('debugger socket timed out')));request.on('error',error=>{probeError=error.message;resolve(false);});});
const invoke=(command,args={})=>page.evaluate(({command,args})=>window.__TAURI_INTERNALS__.invoke(command,args),{command,args});
try{
 const socket=net.createServer();await new Promise(resolve=>socket.listen(0,'127.0.0.1',resolve));const port=socket.address().port;await new Promise(resolve=>socket.close(resolve));
 const env={...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port}`,WEBVIEW2_USER_DATA_FOLDER:path.join(directory,'webview2')};
 child=spawn(path.resolve(executable),['--interactive-test','--test-data-dir',directory],{windowsHide:true,stdio:'ignore',env});
 child.on('error',error=>spawnError=error);
 stage='webview2';
 await until(async()=>{if(spawnError)throw spawnError;assert.equal(child.exitCode,null);return debuggerReady(port);});
 stage='application';
 browser=await chromium.connectOverCDP(`http://127.0.0.1:${port}`);await until(()=>{page=browser.contexts().flatMap(c=>c.pages()).find(p=>p.url().includes('tauri.localhost'));return Boolean(page);});page.on('pageerror',error=>errors.push(String(error)));
 await until(async()=>(await invoke('snapshot')).plugins.some(p=>p.manifest.id==='sodeck.files'&&p.status==='running'));
 const snapshot=await invoke('snapshot');
 assert.equal(path.resolve(snapshot.dataDirectory).toLowerCase(),directory.toLowerCase());
 const files=snapshot.plugins.find(p=>p.manifest.id==='sodeck.files'&&p.status==='running').manifest;
 assert.equal(files.target,snapshot.target);
 assert.equal(files.version,JSON.parse(fs.readFileSync(path.join(plugin,'plugin.json'),'utf8')).version);
 stage='ssh';
 const catalog=await invoke('server_catalog'),changed=await invoke('change_catalog',{revision:catalog.revision,change:{op:'saveServer',draft:{name:'文件编辑器原生验收',host:'127.0.0.1',port:ssh.port,username:ssh.username,authentication:{type:'privateKey',privateKeyPath:ssh.privateKeyPath,secret:{action:'clear'}},route:[]}}});
 await invoke('connection',{command:{op:'start',serverId:changed.selectedId}});await until(async()=>{const [view]=await invoke('connection',{command:{op:'snapshot'}});assert.notEqual(view.state,'failed',JSON.stringify(view.error));if(view.question)await invoke('connection',{command:{op:'answer',attemptId:view.attemptId,questionId:view.question.id,answer:{kind:'hostKey',accept:true}}});return view.state==='connected';});
 const workspace=(await invoke('workspace_snapshot')).workspaces[0];
 await page.locator(`[data-id="${workspace.context.workspaceId}"] [data-workspace-action="select"]`).click();
 stage='editor';
 const open=requestId=>invoke('component_ui',{operation:'action',args:{context:workspace.context,action:{op:'open',key:'sodeck.files:editor',requestId,resourceKey:ssh.remoteFile,params:{path:ssh.remoteFile}}}});
 const opened=await open('native-file-editor');
 const frame=page.frameLocator(`.component-surface[data-view-id="${opened.viewId}"] iframe`),document=fileDocument(frame),host=frame.locator('.code-editor');await document.waitFor();await until(()=>document.isEnabled());
 const draft='server {\n  server_name example.com;\n}\n';await document.fill(draft);await frame.getByLabel('文件语言').selectOption('nginx');await frame.getByRole('button',{name:'搜索',exact:true}).click();await frame.getByRole('textbox',{name:'查找当前文件'}).fill('server');await until(()=>frame.locator('.editor-find-count').textContent().then(text=>text.endsWith('2 处')));await frame.getByRole('button',{name:'下一处',exact:true}).click();assert.equal(await host.evaluate(el=>el.sodeckEditor.model.getLanguageId()),'nginx');assert(await frame.locator('.minimap canvas').count()>0);
 stage='worker';
 // Exercise the bundled Monaco worker directly. A main-thread fallback cannot answer this ping.
 const workerReady=page.waitForEvent('worker',{timeout:10000});
 const ping=host.evaluate(()=>new Promise((resolve,reject)=>{
  const worker=globalThis.MonacoEnvironment.getWorker('','editor');
  const timer=setTimeout(()=>reject(Error('Worker did not answer')),8000);
  worker.onerror=()=>reject(Error('Worker failed to load'));
  const send=(req,method,args)=>worker.postMessage({type:0,vsWorker:1,channel:'default',req,method,args});
  worker.onmessage=({data})=>{
   if(data?.type!==1||data.vsWorker!==1)return;
   if(data.err)return reject(Error('Worker request failed'));
   if(data.seq==='1')send('2','$ping',[]);
   if(data.seq==='2'){clearTimeout(timer);resolve(data.res);}
  };
  worker.postMessage('editor');
  send('1','$initialize',[1]);
 }));
 const [worker,pong]=await Promise.all([workerReady,ping]);
 assert.equal(pong,'pong');
 stage='editing';
 assert.equal(await host.evaluate(el=>el.sodeckEditor.setText('x'.repeat(1048577))),false);assert.equal(await document.inputValue(),draft);
 stage='save';
 await frame.getByRole('button',{name:'保存',exact:true}).click();await frame.getByRole('status').filter({hasText:'已保存到服务器'}).waitFor();assert.equal(fs.readFileSync(ssh.remoteFile,'utf8'),draft);
 await frame.getByRole('button',{name:'关闭搜索'}).click();fs.mkdirSync('artifacts/files-ui',{recursive:true});await page.screenshot({path:'artifacts/files-ui/editor-native.png'});assert.deepEqual(errors,[]);
 const line=await host.locator('.view-lines .view-line').first().boundingBox();
 await page.mouse.move(line.x+2,line.y+line.height/2);await page.mouse.down();await page.mouse.move(line.x+50,line.y+line.height/2,{steps:8});await page.mouse.up();
 assert(await host.evaluate(el=>el.sodeckEditor.model.getValueInRange(el.sodeckEditor.editor.getSelection()).length)>0,'Monaco mouse selection remains available');
 assert(await host.evaluate(el=>el.sodeckEditor.editor.hasTextFocus()));await page.keyboard.press('ControlOrMeta+A');
 assert.equal(await host.evaluate(el=>el.sodeckEditor.model.getValueInRange(el.sodeckEditor.editor.getSelection())),draft,'Monaco keyboard select-all remains local');
 stage='reopen';
 const closed=new Promise(resolve=>worker.once('close',resolve));
 let workerClosed=false;closed.then(()=>{workerClosed=true;});
 await page.locator(`[data-component-action="close"][data-key="${opened.viewId}"]`).click();
 await host.waitFor({state:'detached'});
 await until(()=>workerClosed,'Editor worker remained after the page closed');
 const next=await open('editor-reopened');
 assert.notEqual(next.viewId,opened.viewId);
 const reopened=fileDocument(page.frameLocator(`.component-surface[data-view-id="${next.viewId}"] iframe`));
 await until(()=>reopened.isEnabled());
 assert.equal(await reopened.inputValue(),draft);
 stage='exit';
 const pids=(await invoke('snapshot')).plugins.map(p=>p.pid);await invoke('plugin:window|close',{label:'main'});
 await until(()=>child.exitCode!==null);assert.equal(child.exitCode,0);await until(()=>pids.every(pid=>{try{process.kill(pid,0);return false;}catch{return true;}}));
 assert.deepEqual(errors,[]);
 fs.writeFileSync(path.join(reportDir,'native-editor.json'),JSON.stringify({
  completed:true,worker:true,reopened:true,exited:true,version:snapshot.version,target:snapshot.target,
  plugin:files.version,testCommit:process.env.GITHUB_SHA,elapsedMs:Date.now()-started,
  checks:['local Worker ping under native CSP','syntax and minimap','search','byte limit','SSH save and reopen','selection','worker and plugin exit'],
 },null,2)+'\n');
 console.log('Native WebView2 editor passed: Worker ping, editing, SSH save, release, reopen and exit');
}catch(error){
 const diagnostic={stage,standardUser,elapsedMs:Date.now()-started,platform:process.platform,arch:process.arch,
  exitCode:child?.exitCode,spawnError:spawnError?.code,probe:stage==='webview2'?probeError:undefined,
  error:error.name,code:error.code,pageErrors:errors.length};
 fs.writeFileSync(failureFile,JSON.stringify(diagnostic,null,2)+'\n');
 console.error(JSON.stringify(diagnostic));process.exitCode=1;
}finally{if(child?.exitCode===null){child.kill();await new Promise(resolve=>child.once('exit',resolve));}await browser?.close().catch(()=>{});assert.equal(path.dirname(path.resolve(directory)),path.resolve(os.tmpdir()));assert(path.basename(directory).startsWith('sodeck-file-editor-native-'));fs.rmSync(directory,{recursive:true,force:true,maxRetries:8,retryDelay:250});}
