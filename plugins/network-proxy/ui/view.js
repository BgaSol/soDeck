(() => {
 const t=(key,args={},fallback='')=>globalThis.pluginT?.(key,args,fallback)??fallback.replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
  SoDeckMotion.observeMotion(document);
  const root=document.querySelector('#app'),error=document.querySelector('#error'),P=NetworkPresentation;
  let region=new SoDeckDOM.DomRegion(root),epoch=0,mounted=false,visible=false,readOnly=true,connected=false,writes=0,requestOrder=0,acceptedOrder=0;
  let context,defaults={defaultType:'tcpForward',portMode:'auto',fixedPort:1080},settingsSnapshot;
  let draftRevision='0',navigationRevision='0',sync=Promise.resolve(),inputRevision=0,syncedInput=0,composing=false;
  const ui={catalog:{rules:[]},draft:null,selected:null,busy:new Set(),targets:new Map(),copied:new Map(),feedback:new Map(),saving:false,saveUncertain:false,cancelConfirm:false,deleteConfirm:null};
  const fail=err=>{error.textContent=String(err?.message||err);error.hidden=false;};error.onclick=()=>{error.hidden=true;if(failures||ui.saveUncertain){failures=0;refresh();}};
  const valid=version=>mounted&&version===epoch;
  function settings(snapshot){if(!snapshot)return;if(settingsSnapshot?.definitionToken===snapshot.definitionToken&&BigInt(settingsSnapshot.revision)>BigInt(snapshot.revision))return;settingsSnapshot=snapshot;defaults={...defaults,...snapshot.values};void sodeck.request('settings',{op:'applied',pageId:snapshot.pageId,definitionToken:snapshot.definitionToken,revision:snapshot.revision}).catch(()=>{});}
  function tokens(values){for(const [name,value]of Object.entries(values||{})){if(name==='color-scheme')document.documentElement.style.colorScheme=value;else document.documentElement.style.setProperty('--'+name,value);}}
  function accept(data,order,{editor=false}={}){
    if(order<acceptedOrder)return;acceptedOrder=order;
    revision=data.incomplete?undefined:data.revision;
    if(data.incomplete)queued=true;
    if(Object.hasOwn(data,'creation'))ui.creation=data.creation;
    if(data.catalog){
      for(const row of data.catalog.rules){const old=ui.catalog.rules.find(r=>r.rule.id===row.rule.id);if(!P.ready(row)||old?.run?.snapshot?.listenerId!==row.run?.snapshot?.listenerId){ui.copied.delete(row.rule.id);ui.feedback.delete(row.rule.id);}}
      ui.catalog=data.catalog;
    }
    if(data.navigationRevision!==undefined&&BigInt(data.navigationRevision)>=BigInt(navigationRevision)){
      ui.selected=data.navigation?.selected??null;navigationRevision=data.navigationRevision;
    }
    if(data.draftRevision!==undefined)draftRevision=data.draftRevision;
    reconcile(data);
    if((editor||inputRevision===syncedInput)&&!(ui.saveUncertain&&submission)&&Object.hasOwn(data,'draft'))ui.draft=data.draft;
  }
  function paint(){
    if(!mounted||composing)return;
    const active=document.activeElement,focused=root.contains(active),oldId=active.closest?.('[data-select]')?.dataset.select;
    const entity=active.closest?.('[data-select]'),neighbor=entity?.nextElementSibling?.dataset.select,previous=entity?.previousElementSibling?.dataset.select;
    region.update(root,P.manager(ui));
    if(focused&&(!active.isConnected||active.disabled)){
      ([oldId,neighbor,previous].filter(Boolean).map(id=>root.querySelector(`[data-action="expand"][data-id="${CSS.escape(id)}"]`)).find(Boolean)||root.querySelector('[data-action="create"]'))?.focus({preventScroll:true});
    }
  }
  const invalidPage=()=>new Error(t("read.invalid", {}, "无效的隧道查询"));
  const active=()=>mounted&&visible&&connected&&!readOnly&&!composing&&!writes&&(!ui.saving||ui.saveUncertain);
  let generation=0,pending,queued=false,revision,wanted=-1n,observed=-1n,failures=0,retry,copyTimer,flushing,submission;
  function invalidate(){
    generation++;queued=true;failures=0;clearTimeout(retry);
  }
  async function snapshot(validRead,known){
    const first=await sodeck.request('read',{action:'snapshot',knownRevision:known});
    if(!validRead())return;
    const id=first.revision;
    if(typeof id!=='string'||!/^(0|[1-9]\d{0,19})$/.test(id)||BigInt(id)>18446744073709551615n||
       first.changeRevision!==id||(first.unchanged&&id!==known))throw invalidPage();
    if(first.unchanged)return first;
    let result=first;
    if(typeof first.part==='string'){
      let page=first,text='',offset=0;
      for(;;){
        if(page.revision!==id||page.changeRevision!==id||typeof page.part!=='string'||!page.part)throw invalidPage();
        text+=page.part;
        if(page.next==null)break;
        if(page.next.revision!==id||!Number.isSafeInteger(page.next.offset)||page.next.offset<=offset)throw invalidPage();
        offset=page.next.offset;
        page=await sodeck.request('read',{action:'snapshot',cursor:page.next});
        if(!validRead())return;
      }
      result=JSON.parse(text);
    }
    if(result.revision!==id||result.changeRevision!==id||!Array.isArray(result.catalog?.rules)||result.catalog.rules.length>20)throw invalidPage();
    return result;
  }
  function reconcile(data){
    if(!ui.saveUncertain||data.writePending!==false)return;
    if(submission){
      const receipt=data.saveReceipt;
      if(receipt?.requestId!==submission.requestId||receipt.draftRevision!==submission.draftRevision||
         receipt.ruleId!==submission.ruleId)return;
      if(receipt.state==='committed'&&receipt.ruleRevision===submission.ruleRevision)error.hidden=true;
      else if(receipt.state==='failed')fail(submission.error);
      else return;
    }
    submission=null;ui.saveUncertain=ui.saving=false;inputRevision=syncedInput=0;
    sync=sync.catch(()=>{});
  }
  // One immutable chain at a time. A control operation may require a full
  // snapshot even while flushing, without restarting automatic observations.
  function readCurrent(control=false){
    const versionAtStart=epoch;
    if(pending){
      if(control)return pending.catch(()=>{}).then(()=>valid(versionAtStart)?readCurrent(true):null);
      queued=true;return;
    }
    if(!control&&(!queued||!active()))return;
    const phase=generation,order=++requestOrder,previous=navigationRevision,expected=wanted;
    const current=()=>valid(versionAtStart)&&phase===generation;
    clearTimeout(retry);queued=false;
    let delay,applied;
    pending=snapshot(current,control||ui.saveUncertain?undefined:revision).then(data=>{
      if(!data||!current()||order<acceptedOrder)return null;
      const next=BigInt(data.revision);
      if(next<expected||next<observed)throw invalidPage();
      observed=applied=next;if(failures&&!ui.saveUncertain)error.hidden=true;failures=0;
      if(!data.unchanged){
        accept(data,order);
        paint();
        if(previous!==navigationRevision)reveal(ui.selected);
      }
      return data;
    }).catch(err=>{
      if(!current())return null;
      if(control)throw err;
      fail(err);
      if(!['staleContext','viewClosed','surfaceClosed','invalidParams'].includes(err.data?.code??err.code))delay=[250,1000,3000][failures++];
    }).finally(()=>{
      if(!valid(versionAtStart))return;
      pending=null;
      if(!active())return;
      if(delay)retry=setTimeout(refresh,delay);
      else if(queued||(current()&&applied!=null&&wanted>applied))refresh();
    });
    return pending;
  }
  function refresh(){queued=true;readCurrent();}
  function expireCopies(){
    clearTimeout(copyTimer);if(!mounted)return;
    let next=Infinity,changed=false;
    for(const [id,expiry]of ui.copied){
      if(expiry<=Date.now()){ui.copied.delete(id);ui.feedback.delete(id);changed=true;}
      else next=Math.min(next,expiry);
    }
    if(changed&&visible&&!readOnly)paint();
    if(Number.isFinite(next))copyTimer=setTimeout(expireCopies,Math.max(1,next-Date.now()));
  }
  async function mutation(data,options){
    const version=epoch,order=++requestOrder;
    writes++;
    if(pending)invalidate();
    try{
      const result=await sodeck.request('event',data);
      if(!valid(version))return null;
      accept(result,order,options);
      return result;
    }catch(err){if(valid(version))throw err;return null;}
    finally{if(valid(version)){writes--;readCurrent();}}
  }
  function enqueue(job){const version=epoch;const task=sync.catch(()=>{}).then(()=>valid(version)?job():null);sync=task;return task;}
  function collect(){const form=root.querySelector('form');if(!form||!ui.draft||ui.saving)return;const values=new FormData(form);ui.draft={...ui.draft,name:String(values.get('name')||''),bind:{host:String(values.get('bindHost')||'127.0.0.1'),port:values.has('auto')?0:Number(values.get('port')||1080)}};if(ui.draft.type==='tcpForward')ui.draft.target={host:String(values.get('host')||''),port:Number(values.get('targetPort')||0)};}
  function syncDraft(){
    if(ui.saving)return sync;
    collect();if(!ui.draft)return sync;
    const rule=structuredClone(ui.draft),revision=++inputRevision;
    return enqueue(async()=>{const result=await mutation({action:'draft',rule,draftRevision});if(result&&revision===inputRevision)syncedInput=revision;return result;});
  }
  function reveal(id){if(!id)return;root.querySelector(`[data-select="${CSS.escape(id)}"]`)?.scrollIntoView({block:'nearest'});}
  async function navigate(selected,offset=ui.catalog.offset||0){await enqueue(()=>mutation({action:'navigation',state:{selected,offset},navigationRevision}));paint();}
  async function begin(rule){
    const version=epoch;await sync;if(!valid(version))return;
    if(ui.draft&&inputRevision!==syncedInput){fail(t("draft.unsynced", {}, "草稿尚未同步，请重试"));return;}
    if(ui.draft){const snapshot=await readCurrent(true);if(!snapshot)return;if(snapshot.dirty){await resumeEdit();fail(t("draft.finishFirst", {}, "请先保存或放弃当前草稿"));return;}}
    const result=await enqueue(()=>mutation({action:'edit.begin',rule},{editor:true}));if(!result)return;
    inputRevision=syncedInput=0;ui.cancelConfirm=false;
    await navigate(rule.revision>0?rule.id:null);
    paint();root.querySelector('form input')?.focus({preventScroll:true});
  }
  async function resumeEdit(){if(!ui.draft)return;const id=ui.draft.id;if(ui.draft.revision>0){await enqueue(()=>mutation({action:'edit.reveal'}));paint();reveal(id);}else{paint();root.querySelector('form')?.scrollIntoView({block:'nearest'});}}
  async function settledComposition(){if(!composing)return;await new Promise((resolve,reject)=>{const version=epoch;const finish=()=>{clearTimeout(timeout);root.removeEventListener('compositionend',done);};const done=()=>{finish();setTimeout(()=>valid(version)?resolve():reject(new Error(t("page.unmounted", {}, "页面已卸载"))),0);};const timeout=setTimeout(()=>{finish();reject(new Error(t("input.composing", {}, "输入法组合尚未结束，请完成输入后重试")));},8000);root.addEventListener('compositionend',done);});}
  async function save(){
    await settledComposition();const form=root.querySelector('form');if(!form?.reportValidity())return;
    const version=epoch;await syncDraft();if(!valid(version))return;
    ui.saving=true;paint();error.hidden=true;
    const requestId=crypto.randomUUID();
    const intent={requestId,draftRevision,ruleId:ui.draft.id,ruleRevision:ui.draft.revision+1};
    try{
      const data=await enqueue(()=>mutation({action:'save',requestId,draftRevision:intent.draftRevision},{editor:true}));
      if(data){inputRevision=syncedInput=0;ui.cancelConfirm=false;}
    }catch(err){
      if(!valid(version))return;
      if(err.data?.dispatch==='notSent'||(err.code&&err.data?.dispatch!=='unknown')){
        sync=sync.catch(()=>{});throw err;
      }
      submission={...intent,error:err};ui.saveUncertain=true;
      fail(t("save.unconfirmed", {}, "保存结果待确认，正在查询原提交，请稍候。"));
      try{await readCurrent(true);}
      catch{if(valid(version)&&active())retry=setTimeout(refresh,250);}
    }
    finally{if(valid(version)){ui.saving=ui.saveUncertain;paint();readCurrent();}}
  }
  root.addEventListener('compositionstart',()=>{composing=true;invalidate();});
  root.addEventListener('compositionend',()=>{composing=false;void syncDraft().then(paint).catch(fail).finally(()=>readCurrent());});
  root.addEventListener('input',ev=>{
    if(ui.saving||readOnly)return;
    if(ev.target.closest('form')){ui.cancelConfirm=false;if(!composing)void syncDraft().catch(fail);return;}
    if(ev.target.dataset.check){const id=ev.target.dataset.id,target=ui.targets.get(id)||{host:'',port:443};target[ev.target.dataset.check]=ev.target.value;ui.targets.set(id,target);}
  });
  root.addEventListener('change',ev=>{if(ev.target.name==='auto'){void syncDraft().then(paint).catch(fail);}});
  root.addEventListener('submit',ev=>{ev.preventDefault();if(!readOnly&&!ui.saving)void save().catch(fail);});
  root.addEventListener('click',ev=>{const version=epoch;void(async()=>{
    if(readOnly||ui.saving)return;
    const type=ev.target.closest('[data-type]')?.dataset.type;
    if(type&&ui.draft){collect();ui.draft.type=type;if(type==='socks5')delete ui.draft.target;else ui.draft.target={host:'',port:0};await syncDraft();paint();return;}
    const button=ev.target.closest('[data-action]');if(!button||button.disabled)return;
    const action=button.dataset.action,id=button.dataset.id,row=ui.catalog.rules.find(r=>r.rule.id===id);
    if(id&&!row)return;
    if(action!=='delete')ui.deleteConfirm=null;
    if(action==='expand'){await navigate(ui.selected===id?null:id);return;}
    if(action==='cancelSelection'){await mutation({action:'cancelSelection'});paint();return;}
    if(action==='previous'||action==='next'){await navigate(null,Math.max(0,(ui.catalog.offset||0)+(action==='next'?20:-20)));return;}
    if(action==='resume-edit'){await resumeEdit();return;}
    if(action==='create'){
      const snapshot=await sodeck.request('settings',{op:'get'}).catch(()=>null);if(!valid(version))return;settings(snapshot);
      await begin({id:crypto.randomUUID(),serverId:context.serverId,revision:0,name:'',type:defaults.defaultType,bind:{host:'127.0.0.1',port:defaults.portMode==='fixed'?defaults.fixedPort:0},...(defaults.defaultType==='tcpForward'?{target:{host:'',port:0}}:{})});return;
    }
    if(action==='edit'){await begin(row.rule);return;}
    if(action==='keep-edit'){ui.cancelConfirm=false;paint();return;}
    if(action==='cancel'){
      await sync.catch(()=>{});if(!valid(version))return;const snapshot=await readCurrent(true);if(!snapshot)return;
      if((snapshot.dirty||inputRevision!==syncedInput)&&!ui.cancelConfirm){ui.cancelConfirm=true;paint();return;}
      const result=await enqueue(()=>mutation({action:'edit.cancel',draftRevision},{editor:true}));if(!result)return;inputRevision=syncedInput=0;ui.cancelConfirm=false;paint();return;
    }
    if(action==='copy'){if(P.ready(row)){if(await sodeckClipboard.writeText(P.address(row.run.snapshot.address))===false)return;if(valid(version)){ui.copied.set(id,Date.now()+2500);ui.feedback.set(id,t("listener.copied", {}, "已复制本机入口"));expireCopies();paint();}}return;}
    if(action==='delete'&&ui.deleteConfirm!==id){ui.deleteConfirm=id;paint();return;}
    if(ui.busy.has(id))return;
    const target=ui.targets.get(id)||{host:'',port:443};
    if(action==='check'&&row.rule.type==='socks5'&&(!target.host.trim()||!Number.isInteger(Number(target.port))||Number(target.port)<1||Number(target.port)>65535))throw new Error(t("check.invalidTarget", {}, "请输入检查主机和 1–65535 的端口"));
    ui.busy.add(id);paint();
    try{await mutation({action,id,revision:row.rule.revision,target:{host:target.host,port:Number(target.port)}});}
    finally{if(valid(version)){ui.busy.delete(id);ui.deleteConfirm=null;paint();}}
  })().catch(err=>{if(valid(version))fail(err);});});
  function release(){
    mounted=false;epoch++;invalidate();clearTimeout(copyTimer);pending=null;flushing=null;submission=null;
    region.dispose();
  }
  addEventListener('sodeck:mount',ev=>{
    release();
    mounted=true;writes=0;sync=Promise.resolve();requestOrder=acceptedOrder=0;inputRevision=syncedInput=0;composing=false;
    region=new SoDeckDOM.DomRegion(root);const m=ev.detail;document.title=t('plugin.name', {}, "网络隧道");context=m.context;
    visible=m.visible!==false;connected=m.connected!==false&&!m.connectionEnded;root.inert=readOnly=true;
    navigationRevision=draftRevision='0';wanted=observed=-1n;revision=undefined;
    ui.targets.clear();ui.copied.clear();ui.feedback.clear();ui.busy.clear();ui.saveUncertain=ui.saving=Boolean(m.data.writePending);
    ui.catalog={rules:[]};ui.draft=null;ui.creation=null;ui.selected=null;ui.cancelConfirm=false;ui.deleteConfirm=null;error.hidden=true;
    accept(m.data,0,{editor:true});tokens(m.tokens);settings(m.settings);paint();sodeck.prepared(true);
  });
  function recover(){
    root.inert=readOnly=false;
    expireCopies();
    paint();refresh();
  }
  addEventListener('sodeck:surfaceReady',recover);
  addEventListener('sodeck:transferCancelled',()=>{
    if(flushing?.freeze){
      sodeck.flushed(flushing.id,t("page.cancelled", {}, "界面交接已取消"));
      flushing=null;
    }
    recover();
  });
  addEventListener('sodeck:viewChanged',({detail})=>{
    const next=BigInt(detail.revision);
    if(next<=wanted||next<=observed)return;
    wanted=next;
    if(!pending)refresh();
  });
  addEventListener('sodeck:contextChanged',()=>{root.inert=readOnly=true;release();});
  addEventListener('sodeck:resumed',()=>{expireCopies();refresh();});
  addEventListener('sodeck:settingsChanged',ev=>settings(ev.detail.settings));
  addEventListener('sodeck:textMenuError',ev=>fail(ev.detail));
  addEventListener('sodeck:localeChanged',()=>{document.title=t('plugin.name', {}, "网络隧道");paint();});
  addEventListener('sodeck:themeChanged',ev=>tokens(ev.detail.tokens));
  addEventListener('sodeck:visibilityChanged',ev=>{
    visible=ev.detail.visible;invalidate();
    if(visible){expireCopies();paint();readCurrent();}
  });
  addEventListener('sodeck:connectionChanged',ev=>{
    connected=ev.detail.connected&&!ev.detail.connectionEnded;invalidate();readCurrent();
  });
  addEventListener('sodeck:flush',async({detail})=>{
    const version=epoch;flushing=detail;
    const current=()=>valid(version)&&flushing===detail;
    try{
      if(detail.freeze){root.inert=readOnly=true;invalidate();}
      await settledComposition();
      if(!current())return;
      if(ui.saveUncertain){
        await readCurrent(true);
        if(!current())return;
        if(ui.saveUncertain)throw new Error(t("save.waiting", {}, "保存结果待确认，请稍候"));
      }
      if(ui.draft)await syncDraft();
      await sync;
      if(!current())return;
      if(!detail.freeze&&readOnly)recover();
      sodeck.flushed(detail.id);
    }catch(err){
      if(!current())return;
      if(detail.freeze)recover();
      sodeck.flushed(detail.id,String(err));
    }finally{if(current())flushing=null;}
  });
  addEventListener('sodeck:unmount',release);
})();
