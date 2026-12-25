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
  let workspaceConnected=false,ended=false,disconnected=false,surfaceReady=false,createParams={};
  let snapshotJob,commandTimer,commandPending=false;
  const targetUnavailable=()=>contextInvalid?!workspaceConnected:disconnected;
  let mounted,initialSize,startup,startedHere=false,prepared=false,startJob,startTimer,startDelay=250,contextInvalid=false;
  let commandJob;
  function updateCreateButton(){
    newTerminal.hidden=!ended||targetUnavailable();
    newTerminal.disabled=!!commandJob||commandPending;
  }
  function scheduleCommand(){
    clearTimeout(commandTimer);
    if(!commandPending||commandJob||!canStart())return;
    commandTimer=setTimeout(()=>sendCommand({action:'terminalCommandStatus'}),1000);
  }
  async function sendCommand(params){
    const job=commandJob=sodeck.request('event',params);
    updateCreateButton();
    try{
      const result=await job;
      if(!disposed&&commandJob===job)commandStatus(result);
    }catch(error){
      if(disposed||commandJob!==job)return;
      // The host handles creation from a history page in the new workspace.
      // There is no matching ticket in the old terminal plugin session.
      commandPending=!contextInvalid;
      if(!targetUnavailable())fail(error);
    }finally{
      if(!disposed&&commandJob===job){
        commandJob=undefined;
        updateCreateButton();
        scheduleCommand();
      }
    }
  }
  function commandStatus(result) {
    if(disposed)return;
    commandPending=!contextInvalid&&result?.status==='pending';
    if(targetUnavailable())return;
    if(commandPending){status.hidden=false;status.textContent=t("startup.pending", {}, "终端请求待确认");}
    else if(result?.error)fail(result.error.message||result.error);
    else if(result?.status==='completed'){status.hidden=false;status.textContent=t("startup.created", {}, "终端页面已创建");}
  }
  let recoveryUnavailable=false;const recoveryNotice=()=>t("history.recoveryUnavailable", {}, "当前终端可继续使用，历史恢复暂不可用；请保留此页面");
  const newTerminal=document.createElement('button');newTerminal.textContent=t("action.newTerminal", {}, "新建终端");newTerminal.hidden=true;newTerminal.className='sd-control';status.after(newTerminal);
  newTerminal.onclick=()=>{
    if(commandJob||commandPending||!surfaceReady||!visible||readOnly||transferFrozen||disposed||targetUnavailable()||!ended)return;
    void sendCommand({action:'createTerminal',requestId:crypto.randomUUID(),params:createParams});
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
    if(id||!canStart()||startup?.state!=='opening')return;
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
    if(disposed||contextInvalid||disconnected)return;
    startup=data.startup;initialSize=data.initialSize||initialSize;
    if(data.streamId){bind(data);return;}
    if(startup?.state==='failed'){
      ended=true;status.classList.remove('starting');fail(startup.error?.message||t("startup.failed", {}, "终端启动失败"));updateCreateButton();return;
    }
    status.textContent=startup?.state==='opening'?t("startup.confirming", {}, "正在确认终端启动…"):t("startup.waiting", {}, "等待终端显示…");
  }
  async function advanceStart(read=false){
    if(id||startJob||!canStart()||startup?.state==='failed')return;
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
    })().catch(error=>{if(canStart()&&!id)status.textContent=t("startup.unconfirmed", {}, "终端启动结果待确认：")+String(error);}).finally(()=>{startJob=undefined;pollStart();});
    await startJob;
  }
  async function resumeDisplay(){
    if(disposed||transferFrozen||!visible||!surfaceReady||readOnly)return;
    if(!id){void advanceStart(startup?.state==='opening');return;}
    await appearance.apply();await enqueueSize(true);if(!disposed&&!transferFrozen&&visible){search.resume();reading.resume();}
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
  let savedReading='',saveTimer,saveQueued=false,failures=0,retryAt=0,flushing,generation=0;
  const writable=()=>id&&surfaceReady&&!readOnly&&!disposed;
  const dirty=()=>offset!==savedOffset||savedReading!==reading.revision();
  const safe=()=>writable()&&!restoring&&caughtUp&&escape==='normal'&&!utf8;
  function stopSave(){clearTimeout(saveTimer);saveTimer=undefined;}
  function scheduleSave(){
    if(saveTimer!==undefined||saveQueued||snapshotJob||transferFrozen||flushing||failures>3||!safe()||!dirty())return;
    const due=Math.max(lastSave+10000,retryAt);
    saveTimer=setTimeout(()=>{
      saveTimer=undefined;
      saveQueued=true;
      // Capture after the ACK of the last queued frame. Upload runs outside
      // the output chain, so subsequent frames can continue to be consumed.
      chain=chain.then(()=>{
        saveQueued=false;
        if(transferFrozen||flushing||!safe()||!dirty()||snapshotJob)return;
        void checkpoint().catch(()=>{}); // The same failure policy also covers forced saves.
      });
    },Math.max(0,Math.ceil(due-performance.now())));
  }
  reading.onChanged(scheduleSave);
  async function checkpoint(){
    if(!safe()||!dirty())return;
    const original=generation,stream=id;
    const current=()=>writable()&&original===generation&&stream===id;
    const watermark=offset;
    const readingRevision=reading.revision();
    snapshotJob=(async()=>{
      const metadata={cols:terminal.cols,rows:terminal.rows,viewportY:terminal.buffer.active.viewportY,selection:terminal.getSelectionPosition()};
      let readingFrames;
      try{readingFrames=reading.checkpoint();}catch(error){throw Object.assign(error,{permanent:true});}
      let began=false,size=0,used=0;const pending=new Uint8Array(16384);
      const upload=async(done=false)=>{if(!current())throw new Error(t("window.replaced", {}, "终端窗口已更换"));await request({op:'checkpoint',offset:watermark,data:Array.from(pending.subarray(0,used)),metadata,begin:!began,done});began=true;used=0;};
      async function append(text){
        const bytes=encoder.encode(text);
        size+=bytes.length;
        if(size>128*1024*1024)throw Object.assign(new Error(t("history.capacity", {}, "终端历史超过恢复容量，当前页面仍可使用")),{permanent:true});
        for(let pos=0;pos<bytes.length;){
          const amount=Math.min(16384-used,bytes.length-pos);
          pending.set(bytes.subarray(pos,pos+amount),used);
          used+=amount;pos+=amount;
          if(used===16384)await upload();
        }
      }
      for await(const text of snapshotChunks(terminal,serialize)){
        if(!current())return;
        await append(text);
      }
      for(const text of readingFrames)await append(text);
      await upload(true);
      if(!current())return;
      failures=retryAt=0;
      savedOffset=watermark;savedReading=readingRevision;lastSave=performance.now();reading.storageError();
    })();
    try{
      await snapshotJob;
    }catch(error){
      if(current()){
        reading.storageError(String(error));
        if(error.permanent||['surfaceClosed','invalidParams','resourceLimit'].includes(error.data?.code??error.code))failures=4;
        else retryAt=performance.now()+1000*2**failures++;
      }
      throw error;
    }finally{
      snapshotJob=undefined;
      // A transfer can be cancelled while its forced checkpoint is uploading.
      // Retry eligibility must already be settled when ownership resumes.
      scheduleSave();
      if(!disposed)void enqueueSize().catch(()=>{});
    }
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
    createParams=contextInvalid?{}:mount.data.createParams||{};newTerminal.textContent=createParams.launch?.kind==='command'?t("action.reopenTerminal", {}, "重新打开终端"):t("action.newTerminal", {}, "新建终端");ended=contextInvalid;commandPending=!contextInvalid&&mount.data.commandPending===true;updateCreateButton();
    startup=mount.data.startup;initialSize=mount.data.initialSize;
    reading.mount(mount);appearance.receive(mount.settings);
    status.classList.add('starting');status.textContent=t("startup.preparing", {}, "正在准备终端…");
    if(mount.data.streamId)bind(mount.data);
    else{observeStartup(mount.data);markPrepared();}
    if(disconnected)showDisconnected();
  });
  addEventListener('sodeck:surfaceReady',()=>{readOnly=false;surfaceReady=true;scheduleSave();scheduleCommand();enabled=caughtUp&&!disconnected&&!ended;void resumeDisplay().catch(fail);if(enabled)void publication?.ready().then(()=>location.ready());});
  addEventListener('sodeck:data',event=>{
    chain=chain.then(async()=>{
      if(disposed)return;
      const frame=event.detail.data;
      location.frame(frame.kind,frame.offset);
      reading.frame(frame.kind);
      if(frame.kind==='error'){location.unknown(offset,t("output.unavailable", {}, "终端输出不可用"));fail(frame.metadata);return;}
      if(frame.kind==='recovery'){recoveryUnavailable=frame.metadata?.available===false;if(recoveryUnavailable)fail(recoveryNotice());else if(status.textContent===recoveryNotice()){status.hidden=true;status.classList.remove('error');}}
      if(frame.kind==='reset'){generation++;stopSave();failures=retryAt=utf8=0;escape='normal';caughtUp=false;location.reset();controls.invalidate();stopSize();restoring=true;enabled=false;terminal.reset();offset=frame.offset;savedOffset=offset;const d=frame.metadata;restoredDisplay=d;const size=d?.cols&&d?.rows?d:initialSize;if(size?.cols&&size?.rows)terminal.resize(size.cols,size.rows);if(startedHere)geometry.accepted(initialSize);}
      if(frame.kind==='snapshot')await write(Uint8Array.from(frame.data));
      if(frame.kind==='restore'){restoring=false;savedReading=reading.revision();}
      if(frame.kind==='data'){const bytes=Uint8Array.from(frame.data);await write(bytes);scan(bytes);offset=frame.offset;location.completed();}
      await request({op:'ack',packet:frame.packet});
      if(frame.kind==='caughtUp'){
        caughtUp=true;enabled=surfaceReady&&!disconnected&&!ended;status.classList.remove('starting');status.textContent=recoveryUnavailable?recoveryNotice():t("state.connected", {}, "远程终端 · 已连接");status.hidden=!recoveryUnavailable;status.classList.toggle('error',recoveryUnavailable);document.body.dataset.ready='true';
        // Incoming windows may render before ownership commits. Only the owner saves a checkpoint.
        search.update(true);markPrepared();if(restoredDisplay?.ui?.atBottom)terminal.scrollToBottom();else if(restoredDisplay?.ui?.viewportY!=null)terminal.scrollToLine(restoredDisplay.ui.viewportY);else if(restoredDisplay?.viewportY!=null)terminal.scrollToLine(restoredDisplay.viewportY);const selection=restoredDisplay?.ui?.selection!==undefined?restoredDisplay.ui.selection:restoredDisplay?.selection;if(selection){const p=selection;terminal.select(p.start.x,p.start.y,(p.end.y-p.start.y)*terminal.cols+p.end.x-p.start.x);}search.restore(restoredDisplay?.ui);restoredDisplay=undefined;if(surfaceReady)void resumeDisplay().catch(fail);
        if(surfaceReady&&!disconnected&&!ended)void publication?.ready().then(()=>location.ready());
      }
      if(frame.kind==='end'){reading.interrupt();location.unknown(offset,t("state.exited", {}, "终端已退出"));controls.invalidate();enabled=false;ended=true;stopSize();void enqueueSize().catch(()=>{});status.hidden=false;status.textContent=disconnected?t("connection.reopen", {}, "连接已断开，请在工作台重新连接后新建终端。"):frame.metadata?.error||`${t("state.exited", {}, "终端已退出")}${frame.metadata?.exitCode==null?'':` · ${frame.metadata.exitCode}`}`;updateCreateButton();}
      scheduleSave();
    }).catch(fail);
  });
  function input(text){const marker=submitMarker;submitMarker=undefined;if(transferFrozen||readOnly||!enabled||restoring||disposed){marker?.dispose();return;}const key=mountKey,bytes=encoder.encode(text);if(inputPending+bytes.length>256*1024){marker?.dispose();fail(t("input.capacity", {}, "输入待发送内容超过 256 KiB，请稍后分段粘贴；本次输入未发送"));return;}inputPending+=bytes.length;location.input(text);let sent=false;inputChain=inputChain.then(async()=>{for(let i=0;i<bytes.length;i+=16384){if(disposed||!enabled||restoring||mountKey!==key)return;await request({op:'write',sequence:inputSequence,data:Array.from(bytes.subarray(i,i+16384))});inputSequence++;}sent=true;}).catch(error=>{if(!disposed&&mountKey===key){enabled=false;inputError=error;fail(error);}}).finally(()=>{reading.submitted(marker,sent&&mountKey===key&&!disposed);inputPending-=bytes.length;});}
  terminal.onData(input);
  function pauseDisplay(){
    clearTimeout(startTimer);
    clearTimeout(commandTimer);
    controls.invalidate();stopSize();search.pause();reading.pause();
  }
  function resumeOwner(){
    if(disposed)return;
    transferFrozen=false;
    void publication?.freeze(false);
    scheduleCommand();scheduleSave();
    void resumeDisplay().catch(fail);
  }
  addEventListener('sodeck:flush',async ({detail})=>{
    if(disposed)return;
    flushing=detail;
    const current=()=>!disposed&&flushing===detail;
    try {
      if(controls.composing()||search.composing())throw new Error(t("input.composing", {}, "中文输入仍在组合，请完成输入后再移动"));
      stopSave();
      if(detail.freeze){
        transferFrozen=true;
        pauseDisplay();
        await publication?.freeze(true);
      }
      if(!current())return;
      await inputChain;
      if(inputError)throw inputError;
      if(snapshotJob)await snapshotJob;
      if(!current())return;
      if(writable())await search.flush();
      // Queue only the capture. Late frames remain in the stream's journal.
      let save;
      chain=chain.then(()=>{if(current())save=checkpoint();});
      await chain;
      await save;
      if(!current())return;
      flushing=undefined;
      sodeck.flushed(detail.id);
      if(!detail.freeze)scheduleSave();
    }catch(error){
      if(!current())return;
      flushing=undefined;
      if(transferFrozen)resumeOwner();else scheduleSave();
      sodeck.flushed(detail.id,String(error));
    }
  });
  addEventListener('sodeck:transferCancelled',()=>{
    if(!transferFrozen||disposed)return;
    if(flushing?.freeze){
      sodeck.flushed(flushing.id,t("window.replaced", {}, "终端窗口已更换"));
      flushing=undefined;
    }
    resumeOwner();
  });
  addEventListener('sodeck:visibilityChanged',event=>{
    visible=event.detail.visible;
    if(!visible)pauseDisplay();
    else{scheduleCommand();void resumeDisplay().catch(fail);}
  });
  addEventListener('sodeck:settingsChanged',event=>{mounted.settings=event.detail.settings;appearance.receive({...event.detail.settings,retry:true});location.settings(event.detail.settings);reading.settings(event.detail.settings);if(!id)void advanceStart();});
  function showDisconnected(){
    status.hidden=false;
    status.textContent=contextInvalid?t("connection.replaced", {}, "连接已更换，请在工作台新建终端；此页保留原输出。"):t("connection.disconnected", {}, "连接已断开，请在工作台重新连接；此页保留原输出。");
  }
  function connectionChanged({connected,workspaceConnected:workspace,connectionEnded}){
    if(disposed)return;
    if(connectionEnded&&!contextInvalid){
      contextInvalid=true;
      commandPending=false;
      commandJob=undefined;
      createParams={};
      ended=true;
      newTerminal.textContent=t("action.newTerminal", {}, "新建终端");
    }
    workspaceConnected=workspace===true;
    disconnected=contextInvalid||!connected;
    updateCreateButton();
    if(disconnected){
      clearTimeout(startTimer);
      clearTimeout(commandTimer);
      location.invalidate();publication?.invalidate();reading.interrupt();
      controls.invalidate();enabled=false;stopSize();
      showDisconnected();
      return;
    }
    scheduleCommand();
    if(!id&&!ended)void advanceStart(startup?.state==='opening');
  }
  addEventListener('sodeck:contextChanged',()=>connectionChanged({connectionEnded:true}));
  addEventListener('sodeck:connectionChanged',event=>connectionChanged(event.detail));
  function localize(){Terminal.strings.promptLabel=t('a11y.input',{},'终端输入');Terminal.strings.tooMuchOutput=t('a11y.tooMuchOutput',{},'输出过多，导航到行末以继续阅读。');document.title=t('plugin.name', {}, "终端");newTerminal.textContent=createParams.launch?.kind==='command'?t('action.reopenTerminal', {}, "重新打开终端"):t('action.newTerminal', {}, "新建终端");if(terminal.element){terminal.element.querySelector('textarea')?.setAttribute('aria-label',t('a11y.input', {}, "终端输入"));}if(recoveryUnavailable)fail(recoveryNotice());else if(!id&&!ended&&!contextInvalid&&!disconnected)status.textContent=startup?.state==='opening'?t('startup.confirming', {}, "正在确认终端启动…"):t('startup.waiting', {}, "等待终端显示…");search.theme();reading.update();controls.languageChanged();}
  addEventListener('sodeck:localeChanged',localize);
  addEventListener('sodeck:themeChanged',event=>theme(event.detail.tokens));
  addEventListener('sodeck:focus',()=>{if(!search.focus())terminal.focus();void enqueueSize(true).catch(()=>{});});
  addEventListener('sodeck:activated',()=>publication?.activate());
  addEventListener('sodeck:unmount',()=>{disposed=true;generation++;flushing=undefined;stopSave();clearTimeout(startTimer);submitMarker?.dispose();clearTimeout(commandTimer);stopSize();search.dispose();reading.dispose();buffers.dispose();location.dispose();publication?.dispose();appearance.dispose();controls.dispose();observer.disconnect();terminal.dispose();});
})();
