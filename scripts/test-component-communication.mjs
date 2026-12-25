import {createComponentWorkbench} from './component-workbench-fixture.mjs';
import {completedAction} from './component-command-fixture.mjs';
// Three independently packaged plugins, actual RPC/PTY/SFTP and an isolated OpenSSH daemon.
import assert from 'node:assert/strict';
import {transferWorkbench} from './workbench-transfer-fixture.mjs';
import fs from 'node:fs';import os from 'node:os';import path from 'node:path';
import {spawnSync} from 'node:child_process';
if(!process.env.SODECK_TEST_SSH_PORT){const run=spawnSync(process.execPath,['scripts/test-openssh.mjs','--communication'],{stdio:'inherit',windowsHide:true});process.exit(run.status??1);}
const build=spawnSync('cargo',['build','--manifest-path','src-tauri/Cargo.toml','--features','test-fixtures','--locked','--bin','catalog-fixture'],{stdio:'inherit',windowsHide:true});if(build.status!==0)throw new Error('Core fixture build failed');
const directory=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-communication-'));for(const name of ['cwd-a','cwd-b','manual'])fs.mkdirSync(path.join(directory,name));
const packages=Object.fromEntries(['TERMINAL','FILES','SYSTEM_STATUS'].map(name=>{const directory=process.env['SODECK_TEST_'+name+'_PLUGIN'];assert(directory,'missing '+name+' package');const m=JSON.parse(fs.readFileSync(path.join(directory,'plugin.json'),'utf8'));return [m.id,directory];}));
// Isolate status from file/terminal activity so every workbench snapshot here
// is attributable. Only the browser clock advances. The SDK, core and plugin
// process run their real request/response paths.
async function verifyStatusReads() {
  const id = 'sodeck.system-status';
  const isolated = await createComponentWorkbench(path.join(directory, 'status'), {[id]:packages[id]});
  const {call, requests, errors} = isolated;
  try {
    await call('fixture_load_plugin', {directory:packages[id]});
    const {revision} = await call('server_catalog');
    const saved = await call('change_catalog', {revision, change:{op:'saveServer', draft:{
      name:'Status', host:'fixture.invalid', port:22, username:'ops', route:[],
      authentication:{type:'password', secret:{action:'clear'}}
    }}});
    const page = await isolated.pageFor('main');
    const now = Date.now();
    await page.clock.install({time:now});
    await page.clock.pauseAt(now + 2000);
    await call('workspace_fixture_open', {serverId:saved.selectedId,connectionId:'status',endpoint:'ops@fixture.invalid:22'});
    await page.evaluate(() => manager.refresh());
    const operations = op => requests.filter(r => r.command === 'component_ui' && r.args.operation === op);
    const idle = () => page.evaluate(() => [...manager.components.shells.values()].every(shell =>
      [...shell.surfaces.values()].every(s => s.mounted && !s.readPending)));
    await isolated.wait(async () => {
      await page.clock.runFor(32);
      return operations('read').some(r => r.args.args.query.kind === 'filesystems') && await idle();
    }, 'initial status projection');
    requests.length = 0;
    await page.clock.runFor(300000);
    assert.equal(operations('read').length, 0);
    assert.equal(operations('event').length, 0);
    assert.equal(operations('snapshot').length, 0);
    await page.evaluate(() => manager.setHostVisible(false));
    await page.clock.runFor(300000);
    assert.equal(operations('read').length, 0);
    const roots = () => operations('read').filter(r=>r.args.args.query.action==='snapshot');
    await page.evaluate(() => manager.setHostVisible(true));
    await isolated.wait(async () => {
      await page.clock.runFor(32);
      return roots().length && await idle();
    }, 'resume visible status');
    assert.equal(roots().length,1);
    await page.evaluate(() => window.emitTestEvent('tauri://focus'));
    await isolated.wait(async()=>roots().length>=2 && await idle(),'window reactivation');
    assert.equal(roots().length,2);
    // Replace a Surface while its host is waiting for each asynchronous mount step.
    // Hold the real reply, including the token already allocated by the core.
    for (const step of ['attach','settings_for_surface','ready']) {
      requests.length=0;
      await page.evaluate(step=>{
        const c=manager.components, shell=[...c.shells.values()][0], id=[...shell.surfaces.keys()][0];
        const replace=()=>{
          c.removeSurface(shell.surfaces.get(id));
          shell.surfaces.delete(id);
          c.paint(shell);
        };
        window.race={};
        const call=c.call;
        c.call=async(command,args)=>{
          if ((args?.operation??command)!==step) return call(command,args);
          c.call=call;
          const result=await call(command,args);
          const previous=shell.surfaces.get(id);
          race.token=step==='attach'?result.surfaceId:previous.token;
          replace();
          race.previous=previous;
          return result;
        };
        replace();
      },step);
      await isolated.wait(async()=>{
        await page.clock.runFor(32);
        return roots().length && await idle();
      },'replacement during '+step);
      const old=await page.evaluate(()=>({
        token:race.token, mounted:!!race.previous.mounted, retained:manager.components.shared.bindings.has(race.token),
        live:manager.components.shared.bindings.size
      }));
      assert.equal(old.mounted,false);
      assert(old.token,step);
      assert.equal(old.retained,false);
      assert.equal(old.live,1);
      assert.equal(operations('detach').filter(r=>r.args.args.surfaceId===old.token).length,1);
      assert.equal(roots().length,1);
      assert.notEqual(roots()[0].args.args.surfaceId,old.token);
    }
    assert.deepEqual(errors, []);
    console.log('Five virtual minutes each visible and hidden with stable status: zero reads, events or workbench refreshes. One root read per recovery.');
  } finally {
    await isolated.close();
  }
}
const harness=await createComponentWorkbench(directory,packages);const {call,pageFor,errors,requests,wait}=harness;
try{
 await verifyStatusReads();
 for(const directory of Object.values(packages))await call('fixture_load_plugin',{directory});
 if(process.platform==='win32'){const settings=await call('settings_page',{pluginId:'sodeck.terminal',pageId:'appearance'});await call('save_settings',{pluginId:'sodeck.terminal',pageId:'appearance',input:{requestId:'osc-host',definitionToken:settings.definitionToken,baseRevision:settings.revision,values:{...settings.values,directoryMode:'manual',directoryReportHost:os.hostname()}}});}
 const catalog=await call('server_catalog');const saved=await call('change_catalog',{revision:catalog.revision,change:{op:'saveServer',draft:{name:'组件联动验收',host:'127.0.0.1',port:Number(process.env.SODECK_TEST_SSH_PORT),username:process.env.SODECK_TEST_SSH_USER,authentication:{type:'privateKey',privateKeyPath:process.env.SODECK_TEST_SSH_KEY,secret:{action:'clear'}},route:[]}}});await call('connection',{command:{op:'start',serverId:saved.selectedId}});
 let connection;await wait(async()=>{[connection]=await call('connection',{command:{op:'snapshot'}});if(connection.question)await call('connection',{command:{op:'answer',attemptId:connection.attemptId,questionId:connection.question.id,answer:{kind:'hostKey',accept:true}}});if(connection.state==='failed')throw new Error(JSON.stringify(connection.error));return connection.state==='connected';},'SSH connect');
 await call('connection',{command:{op:'focus',context:connection.context}});
 const main=await pageFor('main'),files=main.frameLocator('iframe[title^="文件 ·"]');const ui=await call('component_ui',{window:'main',operation:'snapshot',args:{}}),workspace=Object.values(ui.workspaces)[0],first=workspace.views.find(v=>v.pluginId==='sodeck.terminal').id;
 const terminal=id=>main.frameLocator(`.component-surface[data-view-id="${id}"] iframe`);await terminal(first).locator('body[data-ready="true"]').waitFor();await wait(()=>files.getByRole('textbox',{name:'远端路径'}).isEnabled(),'file startup');
 const send=async(id,text)=>{await terminal(id).locator('.xterm-helper-textarea').focus();await main.keyboard.type(text);await main.keyboard.press('Enter');};
 async function integrate(id){await terminal(id).locator('body[data-ready="true"]').waitFor();if(process.platform==='win32'){await send(id,'powershell.exe -NoLogo -NoProfile');await send(id,`function prompt { $p = (Get-Location).ProviderPath.Replace('\\','/'); [Console]::Write(([char]27)+']7;file://${os.hostname()}/'+$p+([char]7)); 'PS> ' }`);}else{await terminal(id).locator('.xterm-screen').click({position:{x:10,y:10}});await wait(()=>files.locator('.follow-status summary').textContent().then(text=>text.startsWith('已定位：')),'automatic first prompt without shell configuration');}}
 const cd=async(id,name)=>send(id,process.platform==='win32'?`Set-Location -LiteralPath '${path.join(directory,name).replaceAll("'","''")}'`:`cd '${path.join(directory,name).replaceAll("'","'\\''")}'`);
 const selected=async(frame=files)=>frame.locator('input[aria-label="远端路径"]').inputValue();const expectPath=async(name,frame=files)=>wait(async()=> (await selected(frame)).replaceAll('\\','/').endsWith('/'+name),'follow '+name);
 await integrate(first);assert.equal(await terminal(first).locator('#status.error:visible').count(),0,'no writes before mount acknowledgement');await cd(first,'cwd-a');await expectPath('cwd-a');
 const fileFrame=await main.locator('iframe[title^="文件 ·"]').elementHandle();
 for(const side of ['right','left']){
  await main.evaluate(()=>manager.refresh());
  const button=await main.locator('[data-tool-key="sodeck.files:files"]').boundingBox(),rail=await main.locator(`.server-workbench:visible .${side}-rail [data-tool-zone="top"]`).boundingBox();
  await main.mouse.move(button.x+button.width/2,button.y+button.height/2);await main.mouse.down();await main.mouse.move(rail.x+rail.width/2,rail.y+rail.height/2,{steps:12});await main.mouse.up();
  await wait(()=>main.locator(`.${side}-rail [data-tool-key="sodeck.files:files"]`).getAttribute('aria-expanded').then(value=>value==='true'),'file button follows its panel');
  assert(await fileFrame.evaluate(el=>el.isConnected),'File docking retains the original iframe');await expectPath('cwd-a');
 }
 const stateSurface=requests.findLast(r=>r.command==='component_ui'&&r.args.operation==='state'&&r.args.args.input.op==='subscribe')?.args.args.surfaceId;
 assert(stateSurface,'real surface watch');
 // The sampler must publish independently of opening its own page.
 await wait(()=>files.locator('.mount-row').count().then(n=>n>0),'system-status mount decoration');
 await wait(()=>files.locator('.mount-row').evaluateAll(rows=>rows.some(r=>r.title.includes('可用 '))),'capacity from same producer');
 if(process.platform==='linux')await wait(()=>files.locator('.mount-row').evaluateAll(rows=>rows.length>0&&rows.every(r=>!r.title.includes('部分扫描'))),'complete Linux mount scan reaches file consumer');
 const tree=await files.locator('.tree-row[aria-selected="true"]').count();assert(tree>0);
 const directoryWrites=()=>requests.filter(r=>r.args?.args?.input?.op==='put'&&r.args.args.input.topic==='workspace.location.v1');const beforeCommand=directoryWrites().length;
 await send(first,process.platform==='win32'?'Start-Sleep -Seconds 3':'sleep 3');
 await wait(()=>directoryWrites().length>beforeCommand,'user activation published');const activatedDirectory=directoryWrites().at(-1).args.args.input.value.publicationId;
 await wait(()=>requests.some(r=>r.args?.args?.event?.action==='navigation'&&r.args.args.event.state.follow?.target?.includes(activatedDirectory)&&r.args.args.event.state.follow.handled),'activation applied before manual browsing');
 const manual=path.join(directory,'manual').replaceAll('\\','/');await files.getByRole('textbox',{name:'远端路径'}).fill(manual);await files.getByRole('textbox',{name:'远端路径'}).press('Enter');await expectPath('manual');await main.waitForTimeout(3500);assert((await selected()).endsWith('/manual'),'same cwd does not override manual navigation');
 await files.getByRole('button',{name:'跟随目录',exact:true}).click();await wait(()=>files.getByRole('button',{name:'跟随目录',exact:true}).getAttribute('aria-pressed').then(v=>v==='false'),'disable persisted follow');await cd(first,'cwd-b');await main.waitForTimeout(700);assert((await selected()).endsWith('/manual'));
 await files.getByRole('button',{name:'跟随目录',exact:true}).click();await expectPath('cwd-b');
 // A real non-terminal producer uses exactly the same topic; the consumer has no source-name branch.
 await files.locator('body').evaluate(async(_,location)=>{const p={topic:'workspace.location.v1',key:'current'},record=(await sodeck.request('state',{op:'get',...p})).record;await sodeck.request('state',{op:'put',...p,expectedRevision:record.revision,value:{version:1,publicationId:crypto.randomUUID(),...location}});},{path:process.platform==='win32'?manual.replaceAll('/','\\'):manual,pathStyle:process.platform==='win32'?'windows':'posix',filesystemView:'session-default'});await expectPath('manual');
 const opened=await completedAction(call,{window:'main',context:connection.context,requestId:'second'},await call('component_ui',{window:'main',operation:'command',args:{op:'submit',name:'terminal.open.v1',expectedContext:connection.context,requestId:'second',actionKey:'sodeck.terminal:new-terminal',payload:null}}));await main.evaluate(()=>window.manager.refresh());const second=opened.viewId;await integrate(second);await cd(second,'cwd-a');await expectPath('cwd-a');
 await main.locator(`[data-component-action=select][data-key="${first}"]`).first().click();await expectPath('cwd-b');
 const activeTab=main.locator(`[data-component-action=select][data-key="${first}"]`).first();await activeTab.focus();await main.keyboard.press('End');await expectPath('cwd-a');assert.equal(await main.locator(`[data-component-action=select][data-key="${second}"]`).first().evaluate(el=>el===document.activeElement),true,'keyboard activation retains the tab focus');await main.keyboard.press('Home');await expectPath('cwd-b');

 // Real xterm restores OSC bytes without generating another business observation.
 await main.waitForTimeout(600);await main.reload();await main.waitForFunction(()=>window.ready);await expectPath('cwd-b');
 const hiddenBefore=await selected();await call('component_ui',{window:'main',operation:'action',args:{context:connection.context,action:{op:'collapse',key:'sodeck.files:files',side:'left',zone:'top'}}});await main.evaluate(()=>window.manager.refresh());await cd(first,'cwd-a');await main.waitForTimeout(500);assert.equal(await selected(),hiddenBefore,'hidden file panel does not navigate');await call('component_ui',{window:'main',operation:'action',args:{context:connection.context,action:{op:'open',key:'sodeck.files:files',requestId:'show-files'}}});await main.evaluate(()=>window.manager.refresh());await expectPath('cwd-a');
 fs.mkdirSync('artifacts/communication',{recursive:true});await files.getByRole('tree').evaluate(el=>el.scrollTop=0);await main.screenshot({path:'artifacts/communication/plugins.png'});
 const fakePath=path.join(directory,'cwd-b').replaceAll('\\','/');
 const uri=`file://${os.hostname()}${process.platform==='win32'?'/':''}${fakePath}`;
 const isolatedCommand=process.platform==='win32'?`powershell.exe -NoLogo -NoProfile -Command "[Console]::Write(([char]27)+']7;${uri}'+([char]7)); Write-Output 'sodeck-isolated-directory'; [Console]::ReadLine()"`:`sh -c 'printf "\\033]7;${uri}\\007sodeck-isolated-directory\\n"; read line'`;
 const isolated=await completedAction(call,{window:'main',context:connection.context,requestId:'isolated-command'},await call('component_ui',{window:'main',operation:'command',args:{op:'submit',name:'terminal.open.v1',context:connection.context,requestId:'isolated-command',actionKey:'sodeck.terminal:new-terminal',payload:{launch:{kind:'command',command:isolatedCommand},directoryIntegration:'off'}}}));assert.equal(isolated.status,'completed');
 await main.evaluate(()=>window.manager.refresh());await terminal(isolated.viewId).locator('.xterm-rows').filter({hasText:'sodeck-isolated-directory'}).waitFor();await main.waitForTimeout(1000);
 assert((await selected()).replaceAll('\\','/').endsWith('/cwd-a'),'Command OSC7 cannot navigate the host file service');
 await call('component_ui',{window:'main',operation:'action',args:{context:connection.context,action:{op:'select',viewId:first}}});await main.evaluate(()=>window.manager.refresh());await expectPath('cwd-a');
 // Cancellable tree: force an old resolver to complete after manual navigation.
 const cancellation=await files.locator('.file-tree').evaluate(async()=>{const object=Object.create(window.FileTree.prototype);Object.assign(object,{navigationEpoch:0,contextEpoch:0,disposed:false});const check=object.navigation();object.cancelNavigation(true);try{check();return 'not-cancelled';}catch(error){return error.code;}});assert.equal(cancellation,'cancelled');
 const moved=await transferWorkbench(call,{window:'main',id:connection.context.workspaceId,target:'workspace-communication'},{sourcePage:main,openTarget:()=>pageFor('workspace-communication')}),movedFiles=moved.frameLocator('iframe[title^="文件 ·"]');await expectPath('cwd-a',movedFiles);
 await transferWorkbench(call,{window:'workspace-communication',id:connection.context.workspaceId,target:'main'},{sourcePage:moved,openTarget:async()=>main});await expectPath('cwd-a');
 await call('connection',{command:{op:'disconnect',context:connection.context}});await main.evaluate(()=>window.manager.refresh());await call('connection',{command:{op:'start',serverId:saved.selectedId}});await wait(async()=>{const [next]=await call('connection',{command:{op:'snapshot'}});if(next.question)await call('connection',{command:{op:'answer',attemptId:next.attemptId,questionId:next.question.id,answer:{kind:'hostKey',accept:true}}});if(next.state==='failed')throw new Error(JSON.stringify(next.error));if(next.state==='connected'){connection=next;return true;}return false;},'reconnect');await main.evaluate(()=>window.manager.refresh());
 const reconnected=await completedAction(call,{window:'main',context:connection.context,requestId:'reconnected'},await call('component_ui',{window:'main',operation:'command',args:{op:'submit',name:'terminal.open.v1',expectedContext:connection.context,requestId:'reconnected',actionKey:'sodeck.terminal:new-terminal',payload:null}}));await main.evaluate(()=>window.manager.refresh());await integrate(reconnected.viewId);await cd(reconnected.viewId,'cwd-b');await expectPath('cwd-b');assert.equal(errors.length,0,errors.join('\n'));
 fs.writeFileSync('artifacts/communication/result.json',JSON.stringify({target:process.platform,plugins:Object.keys(packages),shell:process.platform==='win32'?'PowerShell':'bash',checks:['actual shared surface',process.platform==='win32'?'manual OSC7 compatibility':'automatic shell cwd follows active terminal','background mounts and capacity','manual navigation','persistent follow switch','multiple terminals','surface reload','cancelled old resolver','hidden panel','workspace move and return','disconnect and new Context'],passed:true},null,2));console.log('Component communication passed with three real plugin packages.');
}catch(error){console.error(error);console.error('core logs',JSON.stringify(await call('read_logs',{filter:{pluginId:'sodeck.system-status',limit:15}}).catch(e=>String(e))));const state=await call('component_ui',{window:'main',operation:'snapshot',args:{}}).catch(()=>null);const request=requests.findLast(r=>r.command==='component_ui'&&r.args.operation==='state'&&r.args.args.input.op==='subscribe');if(request)console.error('shared projection',JSON.stringify(await call('component_ui',{window:'main',operation:'state',args:{surfaceId:request.args.args.surfaceId,input:{op:'list',expectedContext:request.args.args.input.expectedContext,filter:{topics:['filesystem.mounts.v1','filesystem.capacity.v1']}}}})));console.error('ui',JSON.stringify(state));throw error;
}finally{await harness.close();if(path.dirname(path.resolve(directory))!==path.resolve(os.tmpdir())||!path.basename(directory).startsWith('sodeck-communication-'))throw new Error('Unexpected cleanup path');fs.rmSync(directory,{recursive:true,force:true});}
