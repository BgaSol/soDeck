import assert from 'node:assert/strict';
import {installFixtureEvents} from './events.js';

// Exercise the production page controllers, Tauri listeners and navigation together.
// The fixture only supplies the native commands, clock and workspace projection.
async function startHost({label,failStartup}) {
  const {Shell}=await import('/shell.ts');
  const {ConnectionsUi}=await import('/connections.ts');
  const {startConsole}=await import('/console.ts');
  const {acceptLocale}=await import('/localization.ts');
  acceptLocale({preference:'zh-CN',language:'zh-CN',revision:'1'});
  const desktop={generation:1,visible:true};
  const context={workspaceId:'w',serverId:'s',connectionId:'a',generation:1};
  const state=window.fixture={
    commands:[],acks:[],views:[],unread:0,busy:false,sequence:0,started:Date.now(),failStartup,
    change(...domains) {
      const payload={windowId:label,registration:this.registration,sequence:++this.sequence,domains};
      this.repeat=()=>emitTestEvent('console-changed',payload);
      this.repeat();
    },
    visible(visible) {desktop.visible=visible;emitTestEvent('desktop-state-changed');},
    connect(connected) {
      this.disconnectedAt=connected?undefined:Date.now();
      this.views=[{attemptId:'a',serverId:'s',windowId:label,context,endpoint:'ops@test',state:connected?'connected':'disconnected'}];
      emitTestEvent('connections-changed');
    },
    workspace(serverId) {
      this.project({window:{id:label,activeWorkspace:serverId?'w':null},workspaces:serverId?[{
        context:{...context,serverId},endpoint:'ops@test',connected:serverId==='s',
      }]:[]});
    },
  };
  window.adapter=async (command,args)=>{
    state.commands.push(command);
    if(state.failStartup&&['register_console','snapshot'].includes(command))throw Error('Startup unavailable');
    if(command==='register_console'){state.registration=args.registration;return;}
    if(command==='console_ack'){
      state.acks.push(args);
      if(state.dropAck){state.dropAck=false;throw Error('Lost acknowledgement');}
      return;
    }
    if(command==='console_logs'){if(state.registration===args.registration)state.logs=args.active;return;}
    if(command==='frontend_ready')return;
    if(command==='desktop_state'||command==='desktop_ready')return structuredClone(desktop);
    if(command==='connection'&&args.command.op==='snapshot')return structuredClone(state.views);
    if(command==='unread_count')return state.unread;
    if(command==='read_logs'||command==='read_messages')return [];
    if(command==='login_startup_state')return {enabled:false,state:'disabled'};
    const expired=Date.now()-state.disconnectedAt>=3000;
    const total={serverId:'s',sent:'100',received:'500',sentPerSecond:expired?0:10,receivedPerSecond:expired?0:50};
    const snapshot={
      os:'windows',arch:'x86_64',version:'1.0.0',preferences:{theme:'light',closeBehavior:'background'},
      uptimeMs:Date.now()-state.started,startedAt:state.started,plugins:[],storageErrors:[],
      connectedServers:state.views.filter(v=>v.state==='connected').length,connectingServers:0,unreadCount:state.unread,
    };
    const update={items:{},overview:{busy:state.busy}};
    // Capture values before the delay so old replies can race newer projections.
    if(state.hold===command){
      state.hold=undefined;
      await new Promise(resolve=>state.release=resolve);
    }
    if(command==='settings_catalog')return [];
    if(command==='snapshot')return snapshot;
    if(command==='update_snapshot')return update;
    if(command==='network_snapshot')return {
      connections:structuredClone(state.views),servers:state.views.length?[{...total,name:'Test server'}]:[],plugins:[],note:'sample fixture',
    };
    if(command==='network_sample')return {servers:[total],plugins:[]};
    throw Error('Unhandled command '+command);
  };
  const workspaces={
    setHostVisible(){},setCloseParticipants(){},dispose(){},
    setHostCallbacks(project){state.project=project;state.workspace(null);},
    async start(){},
  };
  const shell=state.shell=new Shell(document.querySelector('#app'),label==='main');
  const connections=new ConnectionsUi(label,views=>shell.connectionsChanged(views),error=>{throw Error(error);});
  shell.attach(workspaces,connections);
  if(label==='main'&&!failStartup)state.hold='update_snapshot';
  void startConsole(shell,workspaces,undefined,connections,undefined,{label,onResized:async()=>()=>{}})
    .then(()=>state.ready=true,error=>state.startError=String(error));
  window.addEventListener('pagehide',()=>connections.dispose(),{once:true});
}

async function checkWindow(browser,url,label,check,{failStartup=false}={}) {
  const page=await browser.newPage();
  page.setDefaultTimeout(5000);
  const errors=[];
  page.on('pageerror',error=>errors.push(String(error)));
  try {
    const start=Date.UTC(2026,0,1);
    await page.clock.install({time:start});
    await page.clock.pauseAt(start+60_000);
    await page.route(url,route=>route.fulfill({contentType:'text/html',body:'<html><body><div id="app"></div></body></html>'}));
    await page.goto(url);
    await page.evaluate(()=>{window.__TAURI_INTERNALS__={};});
    await page.evaluate(installFixtureEvents);
    await page.evaluate(startHost,{label,failStartup});
    const drain=()=>page.evaluate(()=>fixture.commands.splice(0));
    const run=ms=>page.clock.runFor(ms);
    const expectReads=async (expected,reason)=>{
      const reads=(await drain()).filter(command=>!['desktop_state','register_console','console_ack','console_logs'].includes(command));
      assert.deepEqual(reads.sort(),expected.sort(),reason);
    };
    await run(500);
    const startup=await page.evaluate(()=>fixture.startError||fixture.ready);
    assert.equal(startup,true,'A slow update service cannot block startup');
    if(label==='main'&&!failStartup)await page.evaluate(()=>fixture.release());
    const initial=await drain();
    assert.ok(initial.indexOf('register_console')>=0&&initial.indexOf('register_console')<initial.indexOf('snapshot'),'Subscribe before reading');
    if(!failStartup)assert.equal(initial.filter(c=>c==='snapshot').length,1);
    assert.equal(initial.filter(c=>c==='update_snapshot').length,label==='main'?1:0);
    assert.equal(initial.includes('frontend_ready'),!failStartup);
    assert.ok(!initial.includes('network_snapshot'));
    if(failStartup){
      await run(30_000);
      const attempts=initial.concat(await drain()).filter(c=>c==='snapshot').length;
      assert.ok(attempts>1&&attempts<=4,'Failed startup reads have a bounded retry budget');
    }
    await run(300_000);
    assert.deepEqual(await drain(),[],label+' sends no commands while idle for five minutes');
    await check(page,run,expectReads,drain);
    assert.deepEqual(errors,[]);
  } finally {await page.close();}
}

export async function testConsoleSync(browser,url) {
  await checkWindow(browser,url,'main',async (page,run,expectReads,drain)=>{
    const navigate=pageName=>page.evaluate(name=>fixture.shell.navigate(name),pageName);
    await navigate('status');
    await run(500);
    await expectReads(['network_snapshot'],'Empty status reads history once');
    const uptime=()=>page.locator('.status-facts .status-fact:last-child strong').textContent();
    const before=await uptime();
    const observed=await page.locator('.status-updated').textContent();
    await run(300_000);
    assert.notEqual(await uptime(),before,'Visible uptime advances on the local clock');
    assert.deepEqual(await drain(),[],'An empty status page sends no commands for five minutes');
    await page.evaluate(()=>fixture.change('updates'));
    await run(500);
    await expectReads(['update_snapshot'],'Update notifications do not reread status');
    assert.equal(await page.locator('.status-updated').textContent(),observed,'Uptime and update progress cannot change the observation time');
    await navigate('connections');
    await page.evaluate(()=>{fixture.hold='update_snapshot';fixture.change('updates');});
    await run(500);
    await page.evaluate(()=>{fixture.change('updates');fixture.visible(false);});
    await run(500);
    await expectReads(['update_snapshot'],'Hide a host while an update and its invalidation are pending');
    await page.evaluate(()=>{
      fixture.release();
      fixture.acks.length=0;
      fixture.unread=4;
      fixture.dropAck=true;
      fixture.change('application','messages');
      fixture.repeat();
    });
    await run(500);
    await expectReads([],'A hidden host accepts invalidations without reading');
    const acks=await page.evaluate(()=>fixture.acks);
    assert.equal(acks.length,2);
    assert.deepEqual(acks[0],acks[1],'Redelivery after a lost acknowledgement repeats the same confirmation');
    await run(300_000);
    assert.deepEqual(await drain(),[],'A host in the tray sends no commands for five minutes');
    await page.evaluate(()=>fixture.visible(true));
    await run(500);
    await expectReads(['snapshot','update_snapshot','unread_count'],'Restoring consumes only one batch');
    assert.equal(await page.locator('#console-message-count').textContent(),'4');

    await page.evaluate(()=>{fixture.hold='update_snapshot';fixture.change('updates');});
    await run(500);
    await page.evaluate(()=>{
      fixture.busy=true;
      for(let i=0;i<20;i++)fixture.change('updates');
    });
    await run(500);
    await expectReads(['update_snapshot'],'No parallel reads while an update is in flight');
    await page.evaluate(()=>fixture.release());
    await run(500);
    await expectReads(['update_snapshot'],'Twenty changes require one follow-up');
    assert.equal(await page.locator('#updates-button').isVisible(),true,'The last update reaches the top bar');
    await page.evaluate(()=>{
      fixture.repeat();
      emitTestEvent('console-changed',{windowId:'main',registration:'retired',sequence:999,domains:['application']});
    });
    await run(500);
    assert.deepEqual(await drain(),['console_ack'],'Duplicate batches are acknowledged once more and retired registrations are ignored');

    await page.evaluate(()=>{fixture.hold='snapshot';fixture.change('application');});
    await run(500);
    await page.evaluate(()=>{fixture.connect(true);fixture.unread=9;fixture.change('messages');});
    await run(500);
    await page.evaluate(()=>fixture.release());
    await run(500);
    await expectReads(['snapshot','connection','unread_count'],'Connections and unread counts never trigger another application read');
    assert.deepEqual(await page.evaluate(()=>[fixture.shell.snapshot.connectedServers,fixture.shell.snapshot.unreadCount]),[1,9],'A delayed snapshot cannot replace newer counts');
    assert.equal(await page.locator('#console-message-count').textContent(),'9');

    await page.evaluate(()=>{fixture.hold='settings_catalog';});
    await navigate('settings');
    await run(500);
    await expectReads(['settings_catalog','login_startup_state'],'Enter settings without starting network sampling');
    await page.evaluate(()=>fixture.change('updates'));
    await run(2000);
    await expectReads(['update_snapshot'],'Update progress cannot invalidate settings or sample network');
    await page.evaluate(()=>fixture.change('plugins'));
    await run(500);
    await expectReads(['snapshot','update_snapshot'],'In-flight settings reads stay independent of plugin projections');
    await page.evaluate(()=>fixture.visible(false));
    await run(500);
    await page.evaluate(()=>fixture.release());
    await run(500);
    await expectReads([],'An invalidated settings directory cannot reread while hidden');
    await page.evaluate(()=>fixture.visible(true));
    await run(500);
    await expectReads(['snapshot','login_startup_state','settings_catalog'],'Restoring settings consumes the pending directory change once');
    await navigate('logs');
    await run(500);
    assert.equal(await page.evaluate(()=>fixture.logs),true);
    await expectReads(['read_logs'],'One log read on entry');
    await page.evaluate(()=>fixture.change('logs'));
    await run(500);
    await expectReads(['read_logs'],'Log writes affect only the current list');
    const pauseLogs=()=>page.evaluate(()=>document.querySelector('[data-log-action=pause]').click());
    await pauseLogs();
    await page.evaluate(()=>fixture.change('logs'));
    await run(500);
    assert.equal(await page.evaluate(()=>fixture.logs),false);
    await expectReads([],'Pausing unsubscribes and suppresses a late log notification');
    await pauseLogs();
    await run(500);
    await expectReads(['read_logs'],'Resuming logs makes one fresh read');
    await navigate('messages');
    await run(500);
    assert.equal(await page.evaluate(()=>fixture.logs),false);
    await expectReads(['read_messages'],'One message read on entry');
    await page.evaluate(()=>fixture.change('messages'));
    await run(500);
    await expectReads(['read_messages','unread_count'],'Message updates affect only the list and the badge');

    await navigate('status');
    await run(3100);
    await expectReads(['network_snapshot','network_sample','network_sample','network_sample'],'Active status samples lightweight counters once a second');
    assert.equal(await page.locator('.status-server-identity h3').textContent(),'Test server','Lightweight samples retain server names');
    await page.evaluate(()=>{fixture.hold='network_sample';});
    await run(3500);
    await expectReads(['network_sample'],'Skip ticks while the previous sample is pending');
    const pause=()=>page.evaluate(()=>document.querySelector('#pause-status').click());
    await pause();
    await page.evaluate(()=>fixture.release());
    await run(4000);
    await expectReads([],'A late sample cannot restart a paused page');
    await navigate('connections');
    await navigate('status');
    await run(4000);
    await expectReads([],'Paused status stays frozen across navigation');
    await pause();
    await run(1200);
    await expectReads(['snapshot','network_snapshot','network_sample'],'Resuming recalibrates and restarts sampling');
    await page.evaluate(()=>{fixture.hold='network_snapshot';fixture.connect(false);});
    await run(4500);
    await page.evaluate(()=>fixture.release());
    await run(3500);
    const stopped=await drain();
    assert.ok(stopped.includes('network_snapshot'),'Disconnection reads final totals');
    assert.equal(await page.evaluate(()=>fixture.shell.snapshot.network.servers[0].sentPerSecond),0,'A delayed final read cannot leave a positive rate after disconnection');
    await run(300_000);
    assert.deepEqual(await drain(),[],'History alone cannot keep sampling alive');
    // Leave the page before disconnection and return while the last non-zero
    // rate is still in the core's three-second averaging window.
    await navigate('connections');
    await page.evaluate(()=>{fixture.connect(true);});
    await run(250);
    await page.evaluate(()=>{fixture.connect(false);});
    await run(250);
    await navigate('status');
    await run(4000);
    assert.equal(await page.evaluate(()=>fixture.shell.snapshot.network.servers[0].sentPerSecond),0,'Recently disconnected history must settle even when the disconnect happened on a different page');
    await drain();
    await run(300_000);
    assert.deepEqual(await drain(),[],'Rate expiry is a single check');
  });

  await checkWindow(browser,url,'secondary',async (page,run,expectReads,drain)=>{
    await page.evaluate(()=>fixture.connect(true));
    await run(4000);
    await expectReads(['connection'],'A window without a workspace never samples');
    await page.evaluate(()=>fixture.workspace('other'));
    await run(4500);
    assert.ok(!(await drain()).includes('network_sample'),'An unrelated live connection does not activate the footer');
    await page.evaluate(()=>fixture.workspace('s'));
    await run(2100);
    await expectReads(['network_snapshot','network_sample','network_sample'],'Sampling follows the active workspace');
    await page.evaluate(()=>fixture.visible(false));
    await run(4000);
    await expectReads([],'The hidden footer cannot sample');
    await page.evaluate(()=>fixture.visible(true));
    await run(1200);
    const restored=await drain();
    assert.equal(restored.filter(x=>x==='network_snapshot').length,1);
    assert.equal(restored.filter(x=>x==='network_sample').length,1);
    await page.evaluate(()=>window.dispatchEvent(new PageTransitionEvent('pagehide')));
    await drain();
    await page.evaluate(()=>{fixture.change('application');fixture.connect(false);});
    await run(300_000);
    assert.deepEqual(await drain(),[],'Disposal releases timers and listeners');
  });
  await checkWindow(browser,url,'main',async (page,run,expectReads,drain)=>{
    await page.evaluate(()=>fixture.shell.navigate('logs'));
    await run(500);
    assert.equal(await page.locator('#sync-error').isVisible(),true,'Registration failure leaves a retry action');
    await drain();
    await page.evaluate(()=>{fixture.failStartup=false;document.querySelector('#sync-error').click();});
    await run(500);
    assert.equal(await page.evaluate(()=>fixture.logs),true,'A failed registration cannot leave the visible log page unsubscribed');
    assert.equal(await page.locator('#sync-error').count(),0);
    await expectReads(['snapshot','update_snapshot','unread_count','read_logs','frontend_ready'],'Recovery refreshes the current projections and signals readiness once');
  },{failStartup:true});
  console.log('Console sync: five-minute idle windows, invalidations, in-flight reads, sampling and disposal passed');
}
