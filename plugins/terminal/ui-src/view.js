const t=(key,args={},fallback='')=>globalThis.pluginT?.(key,args,fallback)??fallback.replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
import {createGeometry} from './geometry.js';
import {createAppearance} from './appearance.js';
import {createLocation} from './location.js';
import {createLocationPublication} from './location-publication.js';
import {SharedState} from './sdk/state.js';
import {createSearch} from './search.js';
import {snapshotChunks} from './snapshot.js';
import {createBufferState} from './buffer-state.js';
import {createReading} from './reading/view.js';
(() => {
  const host=document.querySelector('#terminal'),status=document.querySelector('#status');
  const terminal=new Terminal({allowProposedApi:true,cursorBlink:true,fontSize:14,lineHeight:1.2,scrollback:100000,convertEol:false});
  const fit=new FitAddon.FitAddon(),serialize=new SerializeAddon.SerializeAddon();terminal.loadAddon(fit);terminal.loadAddon(serialize);
  let id,offset=0,inputSequence=0,chain=Promise.resolve(),inputChain=Promise.resolve(),disposed=false,caughtUp=false,restoring=false,visible=false,enabled=false;
  let savedOffset=0,lastSave=0,escape='normal',utf8=0,inputPending=0,mountKey='';
  let transferFrozen=false,readOnly=false,inputError,restoredDisplay;
  let workspaceConnected=false,ended=false,disconnected=false,opening=false,surfaceReady=false,createParams={};
  let snapshotJob,commandTimer,commandPending=false;
  const targetUnavailable=()=>disconnected&&!(contextInvalid&&workspaceConnected);
  let mounted,initialSize,startup,startedHere=false,prepared=false,startJob,startTimer,startDelay=250,contextInvalid=false;
  async function commandStatus(result) {
    if(disposed)return;
    clearTimeout(commandTimer);
    commandPending=result?.status==='pending';
    newTerminal.disabled=targetUnavailable()||commandPending;
    if(commandPending){status.hidden=false;status.textContent=t("startup.pending", {}, "终端请求待确认");clearTimeout(commandTimer);commandTimer=setTimeout(()=>{if(!disposed&&surfaceReady&&!readOnly&&!transferFrozen)void sodeck.request('event',{action:'terminalCommandStatus'}).then(commandStatus).catch(error=>{fail(error);commandTimer=setTimeout(()=>commandStatus({status:'pending'}),1000);});else commandStatus({status:'pending'});},1000);}
    else if(result?.error)fail(result.error.message||result.error);
    else if(result?.status==='completed'){status.hidden=false;status.textContent=t("startup.created", {}, "终端页面已创建");}
  }
  let recoveryUnavailable=false;const recoveryNotice=()=>t("history.recoveryUnavailable", {}, "当前终端可继续使用，历史恢复暂不可用；请保留此页面");
  const newTerminal=document.createElement('button');newTerminal.textContent=t("action.newTerminal", {}, "新建终端");newTerminal.hidden=true;newTerminal.className='sd-control';status.after(newTerminal);
  newTerminal.onclick=()=>{
    if(opening||commandPending||readOnly||transferFrozen||disposed||(!workspaceConnected&&disconnected)||!ended)return;
    opening=true;newTerminal.disabled=true;
    const requestId=crypto.randomUUID();
    void sodeck.request('event',{action:'createTerminal',requestId,params:createParams}).then(commandStatus).catch(error=>{fail(error);void commandStatus({status:'pending'});}).finally(()=>{opening=false;newTerminal.disabled=targetUnavailable()||commandPending;});
  };
  SoDeckMotion.observeMotion(document);
  const encoder=new TextEncoder();
  const fail=error=>{status.hidden=false;status.textContent=String(error);status.classList.add('error');};
  const buffers=createBufferState(terminal);
  const reading=createReading(terminal,host,buffers,()=>caughtUp&&!restoring&&visible&&!transferFrozen&&!disposed);
  let submitMarker;
  const controls=installTerminalInput(terminal,host,()=>({key:mountKey,canCopy:!disposed&&!restoring,canPaste:enabled&&!restoring&&!disposed&&visible}),fail,()=>search.show(),{submit(){submitMarker?.dispose();submitMarker=reading.submit();},contextActions:row=>reading.contextActions(row)});
  const appearance=createAppearance(terminal,host,()=>visible&&!disposed&&!readOnly&&!transferFrozen&&(!id?startup?.state==='waitingSize':caughtUp&&!restoring),()=>enqueueSize(true),()=>controls.invalidate());
  let publication;
  const location=createLocation(terminal,(value,options)=>{reading.location(value);publication?.observe(value,options);});
  const request=p=>sodeck.request('data',{id,...p});
  const write=bytes=>new Promise(resolve=>terminal.write(bytes,resolve));
  const search=createSearch(terminal,host,metadata=>{
    if(disposed||!surfaceReady||readOnly||restoring||!caughtUp)return Promise.resolve();
    return request({op:'metadata',metadata}).catch(error=>{if(error.data?.code!=='surfaceClosed'&&error.code!=='surfaceClosed')fail(error);});
  },()=>({ready:caughtUp&&!restoring&&!disposed,visible,frozen:transferFrozen}),buffers,reading);
  const geometry=createGeometry(terminal,fit,host,{
    allowed:()=>appearance.settled()&&visible&&!readOnly&&!transferFrozen&&!snapshotJob&&!disposed&&(!id?startup?.state==='waitingSize':caughtUp&&!restoring),
    send:()=>id&&enabled&&!disconnected?size=>request({op:'resize',...size}):null,
    enqueue:work=>{const job=inputChain.then(work);inputChain=job.catch(()=>{});return job;},error:fail
  });
  const enqueueSize=retry=>geometry.measure(retry);
  const stopSize=()=>geometry.stop();
  function markPrepared(){if(!prepared){prepared=true;sodeck.prepared(true);}}
  const canStart=()=>surfaceReady&&visible&&!readOnly&&!transferFrozen&&!disposed&&!disconnected&&!contextInvalid;
  function pollStart(){
    clearTimeout(startTimer);
    if(disposed||id||transferFrozen||(!visible&&!readOnly)||contextInvalid||disconnected)return;
    startTimer=setTimeout(()=>{startTimer=undefined;void advanceStart(true);},startDelay);
    startDelay=Math.min(2000,startDelay*2);
  }
  function bind(data){
    if(disposed||(contextInvalid&&!mounted?.connectionEnded)||!data?.streamId||id)return;
    id=data.streamId;initialSize=data.initialSize;startup=data.startup;
    mounted={...mounted,data:{...mounted.data,...data}};
    publication=createLocationPublication(mounted,{client:new SharedState(mounted),restore:value=>location.restore(value),error:fail});
    location.mount(mounted);reading.mount(mounted);
    void request({op:'attach'}).catch(fail);
  }
  function observeStartup(data){
    if(disposed||contextInvalid)return;
    startup=data.startup;initialSize=data.initialSize||initialSize;
    if(data.streamId){bind(data);return;}
    if(startup?.state==='failed'){
      ended=true;status.classList.remove('starting');fail(startup.error?.message||t("startup.failed", {}, "终端启动失败"));newTerminal.hidden=targetUnavailable();return;
    }
    status.textContent=startup?.state==='opening'?t("startup.confirming", {}, "正在确认终端启动…"):t("startup.waiting", {}, "等待终端显示…");
  }
  async function advanceStart(read=false){
    if(disposed||id||startJob||transferFrozen||contextInvalid||disconnected)return;
    startJob=(async()=>{
      if(read){observeStartup(await sodeck.request('read',{action:'terminalStartup'}));if(id||startup?.state==='failed')return;}
      if(!canStart())return;
      let size;
      if(startup?.state==='waitingSize'){
        await appearance.apply();size=await enqueueSize(true);
        if(!size||!canStart())return;
        startedHere=true;
      }else if(startup?.state==='opening'&&startup.confirm)size=initialSize;
      if(!size)return;
      startup={state:'opening'};
      observeStartup(await sodeck.request('event',{action:'startTerminal',...size}));
    })().catch(error=>{if(!disposed&&!id&&!contextInvalid)status.textContent=t("startup.unconfirmed", {}, "终端启动结果待确认：")+String(error);}).finally(()=>{startJob=undefined;if(!id&&startup?.state!=='failed')pollStart();});
    await startJob;
  }
  async function resumeDisplay(){
    if(!id){void advanceStart();return;}
    await appearance.apply();await enqueueSize(true);if(!disposed){search.resume();reading.resume();}
  }
  function scan(bytes){for(const b of bytes){
    if(utf8){if((b&0xc0)===0x80){utf8--;continue;}utf8=0;}
    if(b>=0xc2){utf8=b<0xe0?1:b<0xf0?2:3;continue;}
    if(escape==='string'){if(b===7)escape='normal';else if(b===27)escape='stringEscape';}
    else if(escape==='stringEscape')escape=b===92?'normal':'string';
    else if(b===27)escape='escape';
    else if(escape==='escape'){if(b===91)escape='csi';else if([93,80,94,95,88].includes(b))escape='string';else if(b>=0x30&&b<=0x7e)escape='normal';}
    else if(escape==='csi'&&b>=0x40&&b<=0x7e)escape='normal';
  }}
  let savedReading='';
  async function checkpoint(force=false){
    if(!id)return;
    if(snapshotJob){if(!force)return;await snapshotJob;}
    if(force)await search.flush();
    if(disposed||!surfaceReady||restoring||!caughtUp||(offset===savedOffset&&reading.revision()===savedReading)||escape!=='normal'||utf8)return;
    if(!force&&performance.now()-lastSave<10000)return;
    const watermark=offset;
    const readingRevision=reading.revision(),readingFrames=reading.checkpoint();
    const metadata={cols:terminal.cols,rows:terminal.rows,viewportY:terminal.buffer.active.viewportY,selection:terminal.getSelectionPosition()};
    snapshotJob=(async()=>{
      let began=false,size=0,used=0;const pending=new Uint8Array(16384);
      const upload=async(done=false)=>{if(disposed||!surfaceReady||readOnly)throw new Error(t("window.replaced", {}, "终端窗口已更换"));await request({op:'checkpoint',offset:watermark,data:Array.from(pending.subarray(0,used)),metadata,begin:!began,done});began=true;used=0;};
      for await(const text of snapshotChunks(terminal,serialize)){
        const bytes=encoder.encode(text);size+=bytes.length;if(size>128*1024*1024)throw new Error(t("history.capacity", {}, "终端历史超过恢复容量，当前页面仍可使用"));
        for(let pos=0;pos<bytes.length;){const amount=Math.min(16384-used,bytes.length-pos);pending.set(bytes.subarray(pos,pos+amount),used);used+=amount;pos+=amount;if(used===16384)await upload();}
      }
      for(const text of readingFrames){const bytes=encoder.encode(text);size+=bytes.length;if(size>128*1024*1024)throw new Error(t("history.capacity", {}, "终端历史超过恢复容量，当前页面仍可使用"));for(let pos=0;pos<bytes.length;){const amount=Math.min(16384-used,bytes.length-pos);pending.set(bytes.subarray(pos,pos+amount),used);used+=amount;pos+=amount;if(used===16384)await upload();}}
      await upload(true);
      savedOffset=watermark;savedReading=readingRevision;lastSave=performance.now();reading.storageError();
    })();
    try{await snapshotJob;}finally{snapshotJob=undefined;if(!disposed)void enqueueSize().catch(()=>{});}
  }
  const observer=new ResizeObserver(()=>{if(id){if(caughtUp)void enqueueSize().catch(fail);}else void advanceStart();});observer.observe(host);
  function theme(tokens){
    Object.entries(tokens||{}).forEach(([k,v])=>document.documentElement.style.setProperty('--'+k,v));
    const palette={background:tokens?.['terminal-background']||tokens?.panel||'#fff',foreground:tokens?.['terminal-foreground']||tokens?.text||'#222',cursor:tokens?.['terminal-cursor']||tokens?.accent||'#5346a6',selectionBackground:tokens?.['terminal-selection']||tokens?.['accent-bg']||'#dad3f3',selectionForeground:tokens?.['terminal-foreground']||tokens?.text||'#222'};
    for(const name of ['black','red','green','yellow','blue','magenta','cyan','white','brightBlack','brightRed','brightGreen','brightYellow','brightBlue','brightMagenta','brightCyan','brightWhite'])if(tokens?.['terminal-'+name])palette[name]=tokens['terminal-'+name];
    palette.scrollbarSliderBackground=tokens?.['sd-scrollbar-thumb']||'#a7adbb';
    palette.scrollbarSliderHoverBackground=tokens?.['sd-scrollbar-hover']||'#818a9b';
    palette.scrollbarSliderActiveBackground=tokens?.['sd-scrollbar-active']||tokens?.accent||'#7661d1';
    terminal.options.theme=palette;controls.themeChanged();
    search?.theme();
    reading.update();
  }
  addEventListener('sodeck:mount',event=>{
    const mount=event.detail;mounted=mount;readOnly=mount.readOnly===true;surfaceReady=false;mountKey=mount.surfaceId+':'+JSON.stringify(mount.context);disconnected=mount.connected===false;contextInvalid=mount.connectionEnded===true;workspaceConnected=mount.workspaceConnected===true;visible=mount.visible;theme(mount.tokens);
    Terminal.strings.promptLabel=t('a11y.input',{},'终端输入');Terminal.strings.tooMuchOutput=t('a11y.tooMuchOutput',{},'输出过多，导航到行末以继续阅读。');terminal.open(host);document.title=t('plugin.name', {}, "终端");terminal.element.querySelector('textarea')?.setAttribute('aria-label',t('a11y.input', {}, "终端输入"));
    createParams=contextInvalid?{}:mount.data.createParams||{};newTerminal.textContent=createParams.launch?.kind==='command'?t("action.reopenTerminal", {}, "重新打开终端"):t("action.newTerminal", {}, "新建终端");if(!contextInvalid&&mount.data.commandPending)void commandStatus({status:'pending'});
    startup=mount.data.startup;initialSize=mount.data.initialSize;
    reading.mount(mount);appearance.receive(mount.settings);
    status.classList.add('starting');status.textContent=t("startup.preparing", {}, "正在准备终端…");
    if(mount.data.streamId)bind(mount.data);
    else{observeStartup(mount.data);markPrepared();pollStart();}
  });
  addEventListener('sodeck:surfaceReady',()=>{readOnly=false;transferFrozen=false;surfaceReady=true;enabled=caughtUp&&!disconnected&&!ended;void resumeDisplay().catch(fail);if(enabled)void publication?.ready().then(()=>location.ready());});
  addEventListener('sodeck:data',event=>{
    chain=chain.then(async()=>{
      if(disposed)return;
      const frame=event.detail.data;
      location.frame(frame.kind,frame.offset);
      reading.frame(frame.kind);
      if(frame.kind==='error'){location.unknown(offset,t("output.unavailable", {}, "终端输出不可用"));fail(frame.metadata);return;}
      if(frame.kind==='recovery'){recoveryUnavailable=frame.metadata?.available===false;if(recoveryUnavailable)fail(recoveryNotice());else if(status.textContent===recoveryNotice()){status.hidden=true;status.classList.remove('error');}}
      if(frame.kind==='reset'){location.reset();controls.invalidate();stopSize();restoring=true;enabled=false;terminal.reset();offset=frame.offset;savedOffset=offset;const d=frame.metadata;restoredDisplay=d;const size=d?.cols&&d?.rows?d:initialSize;if(size?.cols&&size?.rows)terminal.resize(size.cols,size.rows);if(startedHere)geometry.accepted(initialSize);}
      if(frame.kind==='snapshot')await write(Uint8Array.from(frame.data));
      if(frame.kind==='restore')restoring=false;
      if(frame.kind==='data'){const bytes=Uint8Array.from(frame.data);await write(bytes);scan(bytes);offset=frame.offset;location.completed();}
      await request({op:'ack',packet:frame.packet});
      if(frame.kind==='caughtUp'){
        caughtUp=true;enabled=surfaceReady&&!disconnected&&!ended;status.classList.remove('starting');status.textContent=recoveryUnavailable?recoveryNotice():t("state.connected", {}, "远程终端 · 已连接");status.hidden=!recoveryUnavailable;status.classList.toggle('error',recoveryUnavailable);document.body.dataset.ready='true';
        // Incoming windows may render before ownership commits. Only the owner saves a checkpoint.
        search.update(true);markPrepared();if(restoredDisplay?.ui?.atBottom)terminal.scrollToBottom();else if(restoredDisplay?.ui?.viewportY!=null)terminal.scrollToLine(restoredDisplay.ui.viewportY);else if(restoredDisplay?.viewportY!=null)terminal.scrollToLine(restoredDisplay.viewportY);const selection=restoredDisplay?.ui?.selection!==undefined?restoredDisplay.ui.selection:restoredDisplay?.selection;if(selection){const p=selection;terminal.select(p.start.x,p.start.y,(p.end.y-p.start.y)*terminal.cols+p.end.x-p.start.x);}search.restore(restoredDisplay?.ui);restoredDisplay=undefined;if(surfaceReady)void resumeDisplay().catch(fail);
        if(surfaceReady&&!disconnected&&!ended)void publication?.ready().then(()=>location.ready());
      }
      if(frame.kind==='end'){reading.interrupt();location.unknown(offset,t("state.exited", {}, "终端已退出"));controls.invalidate();enabled=false;ended=true;stopSize();void enqueueSize().catch(()=>{});status.hidden=false;status.textContent=disconnected?t("connection.reopen", {}, "连接已断开，请在工作台重新连接后新建终端。"):frame.metadata?.error||`${t("state.exited", {}, "终端已退出")}${frame.metadata?.exitCode==null?'':` · ${frame.metadata.exitCode}`}`;newTerminal.hidden=targetUnavailable();}
    }).catch(fail);
  });
  function input(text){const marker=submitMarker;submitMarker=undefined;if(transferFrozen||readOnly||!enabled||restoring||disposed){marker?.dispose();return;}const key=mountKey,bytes=encoder.encode(text);if(inputPending+bytes.length>256*1024){marker?.dispose();fail(t("input.capacity", {}, "输入待发送内容超过 256 KiB，请稍后分段粘贴；本次输入未发送"));return;}inputPending+=bytes.length;location.input(text);let sent=false;inputChain=inputChain.then(async()=>{for(let i=0;i<bytes.length;i+=16384){if(disposed||!enabled||restoring||mountKey!==key)return;await request({op:'write',sequence:inputSequence,data:Array.from(bytes.subarray(i,i+16384))});inputSequence++;}sent=true;}).catch(error=>{if(!disposed&&mountKey===key){enabled=false;inputError=error;fail(error);}}).finally(()=>{reading.submitted(marker,sent&&mountKey===key&&!disposed);inputPending-=bytes.length;});}
  terminal.onData(input);
  addEventListener('sodeck:flush',async event=>{
    try {
      if(controls.composing()||search.composing())throw new Error(t("input.composing", {}, "中文输入仍在组合，请完成输入后再移动"));
      transferFrozen=event.detail.freeze===true;await publication?.freeze(transferFrozen);if(transferFrozen){stopSize();search.pause();reading.pause();}await inputChain;await chain;
      if(inputError)throw inputError;
      await checkpoint(true);
      sodeck.flushed(event.detail.id);
    }catch(error){if(transferFrozen){transferFrozen=false;void publication?.freeze(false);void resumeDisplay().catch(fail);}sodeck.flushed(event.detail.id,String(error));}
  });
  addEventListener('sodeck:transferCancelled',()=>{transferFrozen=false;void resumeDisplay().catch(fail);});
  addEventListener('sodeck:visibilityChanged',event=>{visible=event.detail.visible;if(!visible){clearTimeout(startTimer);controls.invalidate();stopSize();search.pause();reading.pause();}if(visible)void resumeDisplay().catch(fail);});
  addEventListener('sodeck:settingsChanged',event=>{mounted.settings=event.detail.settings;appearance.receive({...event.detail.settings,retry:true});location.settings(event.detail.settings);reading.settings(event.detail.settings);if(!id)void advanceStart();});
  addEventListener('sodeck:contextChanged',()=>{contextInvalid=true;clearTimeout(startTimer);location.invalidate();publication?.invalidate();});
  addEventListener('sodeck:connectionChanged',event=>{if(!event.detail.connected){location.invalidate();publication?.invalidate();reading.interrupt();}});
  addEventListener('sodeck:contextChanged',()=>{controls.invalidate();enabled=false;stopSize();newTerminal.hidden=targetUnavailable()||!ended;status.hidden=false;status.textContent=t("connection.replaced", {}, "连接已更换，请在工作台新建终端；此页保留原输出。");});
  addEventListener('sodeck:connectionChanged',event=>{if(event.detail.connectionEnded){contextInvalid=true;createParams={};newTerminal.textContent=t("action.newTerminal", {}, "新建终端");}workspaceConnected=event.detail.workspaceConnected===true;disconnected=!event.detail.connected;if(disconnected){clearTimeout(startTimer);controls.invalidate();enabled=false;stopSize();newTerminal.hidden=!(contextInvalid&&workspaceConnected);newTerminal.disabled=opening||commandPending;status.hidden=false;status.textContent=contextInvalid?t("connection.replaced", {}, "连接已更换，请在工作台新建终端；此页保留原输出。"):t("connection.disconnected", {}, "连接已断开，请在工作台重新连接；此页保留原输出。");}else if(ended){newTerminal.hidden=false;newTerminal.disabled=opening||commandPending;}});
  function localize(){Terminal.strings.promptLabel=t('a11y.input',{},'终端输入');Terminal.strings.tooMuchOutput=t('a11y.tooMuchOutput',{},'输出过多，导航到行末以继续阅读。');document.title=t('plugin.name', {}, "终端");newTerminal.textContent=createParams.launch?.kind==='command'?t('action.reopenTerminal', {}, "重新打开终端"):t('action.newTerminal', {}, "新建终端");if(terminal.element){terminal.element.querySelector('textarea')?.setAttribute('aria-label',t('a11y.input', {}, "终端输入"));}if(recoveryUnavailable)fail(recoveryNotice());else if(!id&&!ended&&!contextInvalid&&!disconnected)status.textContent=startup?.state==='opening'?t('startup.confirming', {}, "正在确认终端启动…"):t('startup.waiting', {}, "等待终端显示…");search.theme();reading.update();controls.languageChanged();}
  addEventListener('sodeck:localeChanged',localize);
  addEventListener('sodeck:themeChanged',event=>theme(event.detail.tokens));
  addEventListener('sodeck:focus',()=>{if(!search.focus())terminal.focus();void enqueueSize(true).catch(()=>{});});
  addEventListener('sodeck:activated',()=>publication?.activate());
  addEventListener('sodeck:unmount',()=>{disposed=true;clearTimeout(startTimer);submitMarker?.dispose();clearTimeout(commandTimer);stopSize();search.dispose();reading.dispose();buffers.dispose();location.dispose();publication?.dispose();appearance.dispose();controls.dispose();observer.disconnect();terminal.dispose();});
  // The final output chunk may arrive without another chunk to trigger a checkpoint.
  const timer=setInterval(()=>{if(disposed){clearInterval(timer);return;}chain=chain.then(()=>{void checkpoint().catch(error=>reading.storageError(String(error)));}).catch(()=>{});},1000);
})();
