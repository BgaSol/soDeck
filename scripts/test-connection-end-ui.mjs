import assert from 'node:assert/strict';
import fs from 'node:fs';

// UI boundary faults are controlled here; real transport-to-record propagation is tested in Rust.
export async function testConnectionEndUi(page,url) {
  const errors=[];page.on('pageerror',error=>errors.push(String(error)));
  await page.route(url,route=>route.fulfill({contentType:'text/html',body:String.raw`<html lang="zh-CN"><head><meta charset="UTF-8"></head><body><div id="app"></div><script type="module">
import {Shell} from '/shell.ts';import {ConnectionsUi} from '/connections.ts';import {connectionPresentation} from '/connection-presentation.ts';import {acceptLocale} from '/localization.ts';import '/style.css';
acceptLocale({preference:'zh-CN',language:'zh-CN',revision:'1'});
const context={workspaceId:'end-workspace',serverId:'end-server',connectionId:'old-connection',generation:1};
const last={eventId:context.connectionId,context,detectedAt:1796892511123,intentional:false,summary:'连接被重置'};
const record={...last,target:{name:'测试服务器',protocol:'ssh',endpoint:'65.25.10.47:22',username:'root'},explanation:'系统报告连接被重置，无法确认由哪一端触发。',hint:'可以先重新连接。',route:[{name:'公司104',protocol:'socks5',endpoint:'192.168.1.104:12021',username:null},{name:'测试服务器',protocol:'ssh',endpoint:'65.25.10.47:22',username:'root'}],omittedNodes:0,reason:{code:'connectionReset',nodeIndex:null,systemCode:10054,sshCode:null,detail:null},evidence:[],diagnostic:'SoDeck connection diagnostic v1\nTarget: 65.25.10.47:22\nReason: connectionReset'};
let views=[{attemptId:context.connectionId,serverId:context.serverId,windowId:'main',state:'disconnected',stage:'connected',context,nodeIndex:1,nodeCount:2,endpoint:'65.25.10.47:22',question:null,error:{code:'connectionLost',message:'远程连接已断开',stage:'connected'},lastDisconnection:last}];
let projection={window:{id:'main',role:'main',activeWorkspace:context.workspaceId},workspaces:[{context,name:'测试服务器',endpoint:'root@65.25.10.47:22',connected:false}]};
window.copied='';window.copyFail=false;window.starts=[];window.notifications=[];
const call=async(command,args)=>{
 if(command==='connection_disconnection')return structuredClone(record);
 if(command==='clipboard_text'){if(window.copyFail)throw new Error('clipboard locked');window.copied=args.text;return null;}
 if(command==='connection'){
  if(args.command.op==='start'){window.starts.push(args.command);views=[{...views[0],attemptId:'retry',context:null,state:'connecting',stage:'tcp'}];}
  return structuredClone(views);
 }
 throw new Error(command);
};
const workspaces={setHostCallbacks(changed){this.changed=changed;changed(projection);},setHostVisible(){},async refresh(){this.changed(projection);}};
const shell=new Shell(document.querySelector('#app'),true);const connections=new ConnectionsUi('main',()=>shell.renderStatus(),text=>notifications.push(text),call);shell.attach(workspaces,connections);shell.showWorkbench();
window.subject={shell,connections,context,record,set:async(kind)=>{
 if(kind==='failed')views=[{...views[0],state:'failed',error:{code:'refused',stage:'tcp',message:'连接被拒绝'}}];
 if(kind==='connected'){const next={...context,connectionId:'next',generation:2};projection.workspaces[0]={...projection.workspaces[0],context:next,connected:true};views=[{...views[0],state:'connected',context:next,lastDisconnection:null}];}
 if(kind==='closed'){projection={...projection,window:{...projection.window,activeWorkspace:null},workspaces:[]};views=[];}
 await connections.refresh();await workspaces.refresh();
},translate:()=>acceptLocale({preference:'en',language:'en',revision:'2'}),presentation:()=>connectionPresentation({state:'connected',context:{...context,generation:2},lastDisconnection:last},projection.workspaces[0])};
await connections.refresh();window.ready=true;
</script></body></html>`}));
  await page.goto(url);await page.waitForFunction(()=>window.ready).catch(error=>{throw new Error(`${error}\n${errors.join('\n')}`);});
  const reason=page.locator('#shell-status [data-connection-reason]');
  assert.match(await page.locator('#shell-status').innerText(),/已断开 · 连接被重置/);
  await reason.focus();await page.keyboard.press('Enter');
  const dialog=page.locator('.connection-end-dialog');await dialog.waitFor();
  assert.match(await dialog.innerText(),/公司104/);assert.match(await dialog.innerText(),/192\.168\.1\.104:12021/);
  assert(!(await dialog.locator('details').evaluate(node=>node.open)),'Technical details are initially collapsed');
  await dialog.locator('summary').click();assert.match(await dialog.locator('pre').innerText(),/10054/);
  await page.evaluate(()=>window.copyFail=true);await dialog.locator('[data-end-copy]').click();
  await page.waitForFunction(()=>document.querySelector('[data-end-error]').textContent.includes('clipboard locked'));
  await page.evaluate(()=>window.copyFail=false);await dialog.locator('[data-end-copy]').click();
  await page.waitForFunction(()=>window.copied.includes('connectionReset'));
  assert(await dialog.locator('[data-end-error]').isHidden(),'A successful retry clears the previous clipboard error');
  assert((await page.evaluate(()=>window.copied)).includes('\n'),'Copied diagnostics preserve line breaks');
  const captured=await dialog.locator('.connection-end-body').evaluate(node=>{window.retainedEndBody=node;return node.textContent;});
  await page.evaluate(()=>subject.connections.refresh());
  assert(await dialog.locator('.connection-end-body').evaluate(node=>node===window.retainedEndBody),'Refresh preserves the reading DOM');
  fs.mkdirSync('artifacts/connection-end-ui',{recursive:true});
  for(const theme of ['dopamine','light','dark']){
    await page.evaluate(theme=>document.documentElement.dataset.theme=theme,theme);
    await page.setViewportSize({width:720,height:480});
    assert(await dialog.locator('[data-end-reconnect]').isVisible());
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await page.screenshot({path:'artifacts/connection-end-ui/'+theme+'.png'});
  }
  await page.keyboard.press('Escape');await dialog.waitFor({state:'hidden'});
  assert(await reason.evaluate(node=>node===document.activeElement),'Escape returns keyboard focus');
  await reason.click();await dialog.waitFor();await dialog.locator('[data-end-reconnect]').click();await dialog.waitFor({state:'hidden'});
  assert.equal(await page.evaluate(()=>window.starts.length),1);
  assert.equal(await page.evaluate(()=>window.starts[0].expectedContext.connectionId),'old-connection','History reconnect carries its exact original Context');
  assert.match(await page.locator('#shell-status').innerText(),/正在重新连接/);
  await reason.click();await dialog.waitFor();assert(await dialog.locator('[data-end-reconnect]').isDisabled());
  await page.evaluate(()=>subject.set('failed'));
  assert.match(await page.locator('#shell-status').innerText(),/本次重连失败：连接被拒绝/);
  assert.match(await dialog.innerText(),/连接被重置/);
  assert(await dialog.locator('[data-end-reconnect]').isEnabled());
  await page.evaluate(()=>subject.set('connected'));
  assert(await dialog.locator('[data-end-reconnect]').isDisabled(),'New generation disables history actions');
  assert.match(await dialog.innerText(),/这是上次连接的记录/);
  assert.match(await page.locator('#shell-status').innerText(),/已连接/);
  assert.equal(await page.locator('#shell-status [data-connection-reason]').count(),0);
  await page.evaluate(()=>subject.translate());assert.equal(await dialog.locator('[data-end-copy]').innerText(),'Copy diagnostics');
  assert.match(await dialog.innerText(),/系统报告连接被重置/,'Historical explanation retains its original language');
  await page.evaluate(()=>subject.set('closed'));
  assert(await dialog.locator('[data-end-reconnect]').isDisabled());
  assert.match(await dialog.locator('.connection-end-body').innerText(),/65\.25\.10\.47/);
  assert(captured.includes('连接被重置'));assert.deepEqual(errors,[]);
  await page.evaluate(()=>{subject.connections.dispose();subject.shell.dispose?.();});
}
