/* Task presentation only. The external plugin process continues when this iframe is hidden. */
(() => {
 const t=(key,args={},fallback='')=>globalThis.pluginT?.(key,args,fallback)??fallback.replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
  const terminal = state => ['completed', 'partial', 'failed', 'cancelled', 'needsReview'].includes(state);
  const labels = {  get queued(){return t("task.waiting", {}, "等待");}, get scanning(){return t("task.scanning", {}, "正在统计");}, get running(){return t("task.processing", {}, "处理中");}, get cancelling(){return t("task.cancelling", {}, "正在取消");},get awaitingConflict(){return t("task.conflict", {}, "等待处理同名");}, get completed(){return t("task.completed", {}, "完成");}, get partial(){return t("task.partial", {}, "部分失败");}, get failed(){return t("task.failed", {}, "失败");}, get cancelled(){return t("task.cancelled", {}, "已取消");}, get needsReview(){return t("task.review", {}, "请核对提交结果");}  };
  const kinds = { get upload(){return t("action.upload", {}, "上传");},get download(){return t("action.download", {}, "下载");},get copy(){return t("action.copy", {}, "复制");},get move(){return t("action.move", {}, "移动");},get delete(){return t("action.delete", {}, "删除");},get mkdir(){return t("action.mkdir", {}, "新建文件夹");},get createEmpty(){return t("action.createFile", {}, "新建文件");},get rename(){return t("action.rename", {}, "重命名");} };
  const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
  const phases = { get preparing(){return t("transfer.preparing", {}, "正在准备");},get transferring(){return t("transfer.transferring", {}, "正在传输");},get finalizing(){return t("transfer.verifying", {}, "字节已传完，正在校验与保存");},get committing(){return t("transfer.saving", {}, "字节已传完，正在保存");},get finished(){return t("transfer.saved", {}, "文件已保存");} };
  const stages = { get prepare(){return t("phase.prepare", {}, "准备");},get read(){return t("phase.read", {}, "读取");},get write(){return t("phase.write", {}, "写入");},get flush(){return t("phase.flush", {}, "刷盘");},get close(){return t("phase.close", {}, "关闭文件");},get metadata(){return t("phase.attributes", {}, "保存属性");},get verifySource(){return t("phase.verifySource", {}, "校验来源");},get verifyTarget(){return t("phase.verifyDestination", {}, "校验目标");},get commit(){return t("phase.commit", {}, "提交文件");} };
  const faultText=(text,facts)=>text?[(stages[facts?.error?.stage]||facts?.error?.stage),text].filter(Boolean).join(t("error.prefix", {}, "失败：")):'';
  window.FileTransferRate = class {
    constructor(){this.samples=[];this.id=null;this.rate=null;this.updated=0;}
    read(operation,now){
      const bytes=Number(operation.received);
      if(this.id!==operation.id || (this.samples.length && bytes<this.samples.at(-1).bytes)){
        this.id=operation.id;this.samples=[{at:now,bytes}];this.rate=null;this.updated=now;return null;
      }
      if(now-this.updated<500)return this.rate;
      this.updated=now;this.samples.push({at:now,bytes});
      while(this.samples.length>2 && this.samples[1].at<=now-2000)this.samples.shift();
      const first=this.samples[0];this.rate=now>first.at?(bytes-first.bytes)/(now-first.at)*1000:0;
      return this.rate;
    }
  };
  window.FileTransfers = class {
    constructor({ fileId, data, event, request, message, host, target, ambiguous, refresh }) {
      Object.assign(this, { fileId, data, event, request, message, host, target, ambiguous, refresh });
      this.localeListener=()=>{void this.poll();};addEventListener('sodeck:localeChanged',this.localeListener);
      this.closed = new Map(); this.earlyClosed = new Map();
      this.closeListener = e => { const resolve = this.closed.get(e.detail.ticket); if (resolve) { this.closed.delete(e.detail.ticket); resolve(e.detail); } else if(this.earlyClosed.size<16)this.earlyClosed.set(e.detail.ticket,e.detail); };
      addEventListener('sodeck:viewsClosed', this.closeListener);
      this.contextEpoch = 0; this.visible = true; this.running = false; this.last = new Map();
      this.rates=new Map();
      this.conflictAll=new Map();
      this.panel = document.createElement('details'); this.panel.className = 'transfer-panel';this.panel.setAttribute('data-motion-details','');
      this.summary = document.createElement('summary'); this.summary.textContent = t("task.title", {}, "文件任务");
      this.body = document.createElement('div'); this.body.className = 'transfer-list';
      this.groups = {};
      for (const [key,label] of [['attention',t("task.needsAttention", {}, "需要处理")],['active',t("task.active", {}, "进行中")],['completed',t("task.finished", {}, "已完成")]]) {
        const group=document.createElement(key==='completed'?'details':'section');group.className='transfer-group';
        const heading=document.createElement(key==='completed'?'summary':'h4');heading.textContent=label;
        const list=document.createElement('div');group.append(heading,list);this.body.append(group);this.groups[key]={group,heading,list,label};
      }
      SoDeckMotion.observeMotion(document);this.panel.append(this.summary, this.body); host.append(this.panel); this.timer = setTimeout(() => this.poll(), 350);
    }
    async input(action, args = {}) {
      const epoch = this.contextEpoch;
      let result = await this.data(action, args);
      if (result.state === 'waitingInput') {
        const operationId = result.id;
        try {
          do { await sleep(150); result = await this.data('operation.poll', { operationId }); } while (result.state === 'waitingInput');
          if (result.state !== 'completed') throw new Error(result.error?.message || t("picker.failed", {}, "选择文件失败"));
          result = result.result;
        } finally { await this.data('operation.release', { operationId }).catch(() => {}); }
      }
      if (epoch !== this.contextEpoch || this.disposed) {
        if(result.inputId)await this.data('input.release',{inputId:result.inputId}).catch(()=>{});
        throw new Error(t("context.changed", {}, "目标页面或连接已切换，请重新操作"));
      }
      return result;
    }
    async start(parameters) {
      const epoch=this.contextEpoch;
      if(parameters.roots) {parameters={...parameters,selectionId:await this.selection(parameters.roots)};delete parameters.roots;}
      try {
      const prepared=await this.event({action:'prepareBatch',parameters});
      if(prepared.closeViews?.length) {
        const result=await this.request('closeViews',{viewIds:prepared.closeViews});
        const closed=this.earlyClosed.get(result.ticket)||await new Promise(resolve=>this.closed.set(result.ticket,resolve));
        this.earlyClosed.delete(result.ticket);
        if(closed.error)throw new Error(closed.error);
        if(!closed.accepted)return;
      }
      if(epoch!==this.contextEpoch||this.disposed)throw new Error(t("context.changed", {}, "目标页面或连接已切换，请重新操作"));
      const result=await this.event({ action: 'startBatch', parameters });
      if(result.batchId)this.last.set(result.batchId,'queued');
      this.panel.open = true; await this.poll();
      } finally { if(parameters.selectionId)await this.event({action:'selection.release',selectionId:parameters.selectionId}).catch(()=>{}); }
    }
    async selection(roots) {
      const selectionId=crypto.randomUUID();
      await this.event({action:'selection.begin',selectionId});
      try {
        let page=[];
        for(const path of roots){if(new TextEncoder().encode(JSON.stringify([...page,path])).length>12000){await this.event({action:'selection.append',selectionId,roots:page});page=[];}page.push(path);}
        if(page.length)await this.event({action:'selection.append',selectionId,roots:page});
        return selectionId;
      }catch(error){await this.event({action:'selection.release',selectionId}).catch(()=>{});throw error;}
    }
    async destination() {return this.ambiguous?.()?this.ask('picker.confirmDirectory','picker.remoteDirectory',true,this.target()):this.target();}
    async upload(directory = false, source = null, targetPath = null) {
      const epoch=this.contextEpoch;
      if(targetPath==null)targetPath=await this.destination();if(targetPath==null)return;
      const input = source || await this.input('input.chooseUpload', { directory });
      if (input.cancelled || input.empty) return;
      if(epoch!==this.contextEpoch||this.disposed){await this.data('input.release',{inputId:input.inputId}).catch(()=>{});throw new Error(t("context.uploadChanged", {}, "目标连接已变化，请重新上传"));}
      await this.start({ kind: 'upload', inputId: input.inputId, targetPath });
    }
    async download(roots) {
      if (!roots.length) return;
      const epoch=this.contextEpoch;
      const info = roots.length === 1 ? await this.data('stat', { path: roots[0] }) : null;
      const single = info?.attrs.kind === 'file';
      const input = await this.input('input.chooseDownload', { single, name: roots[0].split('/').pop() });
      if (input.cancelled) return;
      if(epoch!==this.contextEpoch||this.disposed){await this.data('input.release',{inputId:input.inputId}).catch(()=>{});throw new Error(t("context.downloadChanged", {}, "来源连接已变化，请重新下载"));}
      await this.start({ kind: 'download', roots, inputId: input.inputId, single });
    }
    async pasteState(targetPath, validateTarget = false) {
      const epoch=this.contextEpoch;
      const [revision,info]=await Promise.all([this.input('input.revision'),validateTarget?this.data('stat',{path:targetPath}):Promise.resolve(null)]);
      if(info&&info.attrs.kind!=='directory')throw new Error(t("destination.notDirectory", {}, "目标不是目录"));
      const remote=await this.event({action:'clipboardStatus',revision:revision.revision,targetPath});
      if(epoch!==this.contextEpoch||this.disposed)throw new Error(t("context.destinationChanged", {}, "目标连接已变化"));
      return {revision:revision.revision,clipboardId:remote.clipboardId,source:remote.remote?'remote':revision.hasFiles===true?'local':revision.hasFiles===false?'none':'unknown',canPaste:remote.remote===true||revision.hasFiles===true,reason:remote.reason||t("clipboard.empty", {}, "没有可粘贴的文件")};
    }
    async paste(targetPath = null, expected = null) {
      const epoch=this.contextEpoch;
      if(targetPath==null)targetPath=await this.destination();if(targetPath==null)return;
      if(epoch!==this.contextEpoch||this.disposed)throw new Error(t("context.pasteChanged", {}, "目标连接已变化，请重新粘贴"));
      const originalTarget=this.target(),focus=document.activeElement;
      const state=await this.pasteState(targetPath,true);
      if(expected&&(state.revision!==expected.revision||state.clipboardId!==expected.clipboardId||state.source!==expected.source))throw new Error(t("clipboard.changed", {}, "剪贴板已变化，请重新粘贴"));
      if(!document.hasFocus() || document.activeElement!==focus || epoch!==this.contextEpoch || this.target()!==originalTarget)throw new Error(t("clipboard.targetChanged", {}, "粘贴目标已变化，请重新粘贴"));
      if(state.source==='remote'){
        const selectionId=crypto.randomUUID();
        const remote=await this.event({action:'pasteEntries',revision:state.revision,clipboardId:state.clipboardId,selectionId});
        if(!remote.selectionId)throw new Error(t("clipboard.changed", {}, "剪贴板已变化，请重新粘贴"));
        try {
          const current=await this.input('input.revision');
          if(current.revision!==state.revision||!document.hasFocus()||document.activeElement!==focus||epoch!==this.contextEpoch||this.target()!==originalTarget)throw new Error(t("clipboard.bothChanged", {}, "粘贴目标或剪贴板已变化，请重新粘贴"));
          await this.start({kind:remote.kind,selectionId:remote.selectionId,targetPath,clipboard:true});
        } finally {await this.event({action:'selection.release',selectionId}).catch(()=>{});}
        return;
      }
      if(state.source==='none'||(expected&&!state.canPaste))throw new Error(state.reason);
      const input = await this.input('input.clipboard');
      if (input.empty) { this.message(t("clipboard.noLocalFiles", {}, "系统剪贴板中没有本地文件或文件夹")); return; }
      if(input.revision!==state.revision||!document.hasFocus() || document.activeElement!==focus || epoch!==this.contextEpoch || this.target()!==originalTarget){await this.data('input.release',{inputId:input.inputId}).catch(()=>{});throw new Error(t("clipboard.bothChanged", {}, "粘贴目标或剪贴板已变化，请重新粘贴"));}
      await this.upload(false, input,targetPath);
    }
    async copy(roots,cut=false) {
      if(cut)throw new Error(t("action.moveUnsupported", {}, "当前后端不支持原子无覆盖移动；请使用复制"));
      if(!roots.length)return;
      const epoch=this.contextEpoch;
      const revision=await this.input('input.revision');
      const selectionId=await this.selection(roots);
      try {if(epoch!==this.contextEpoch||this.disposed)throw new Error(t("context.copyChanged", {}, "来源连接已变化，请重新复制"));await this.event({action:'copyEntries',selectionId,cut,revision:revision.revision});}
      finally {await this.event({action:'selection.release',selectionId}).catch(()=>{});}
      this.message(t(cut?'clipboard.cutCount':'clipboard.copiedCount',{count:roots.length}));
      dispatchEvent(new Event('sodeck:fileClipboardChanged'));
    }
    async mutate(kind, roots, targetPath = null) {
      if (kind === 'rename' || kind === 'move') throw new Error(t("action.renameUnsupported", {}, "当前后端不支持原子无覆盖移动/改名"));
      const epoch=this.contextEpoch;
      if (kind === 'delete') {
        if (!await this.ask('delete.question','delete.warning',false,'',{count:roots.length})) return;
        if(epoch!==this.contextEpoch||this.disposed)throw new Error(t("context.retry", {}, "目标连接已变化，请重新操作"));
        await this.start({ kind, roots }); return;
      }
      const base = kind === 'rename' ? roots[0].slice(0, roots[0].lastIndexOf('/')) || '/' : targetPath ?? await this.destination();
      if(base==null)return;
      const name = await this.ask(kind === 'mkdir' ? 'action.mkdir' : kind === 'createEmpty' ? 'action.createFile' : 'action.rename', 'field.name', true, kind === 'rename' ? roots[0].split('/').pop() : '');
      if (name == null) return;
      if(epoch!==this.contextEpoch||this.disposed)throw new Error(t("context.retry", {}, "目标连接已变化，请重新操作"));
      if (!name || name === '.' || name === '..' || name.includes('/') || name.includes('\0')) throw new Error(t("validation.filename", {}, "文件名无效"));
      const path = base.replace(/\/$/, '') + '/' + name;
      await this.start(kind === 'rename' ? { kind, path: roots[0], destination: path } : { kind, path });
    }
    ask(title, detail, input, initial = '',args={}) {
      return new Promise(resolve => {
        const dialog = document.createElement('dialog'); dialog.className = 'file-dialog';
        const heading = document.createElement('h3'); globalThis.pluginBind?.(heading,title,'textContent',args);
        const text = document.createElement('p'); globalThis.pluginBind?.(text,detail);
        const field = document.createElement('input'); field.value = initial; globalThis.pluginBind?.(field,detail,'@aria-label');
        const footer = document.createElement('div'); footer.className = 'file-dialog-actions';
        const finish = value => { SoDeckMotion.exitMotion(dialog);dialog.close(); dialog.remove(); resolve(value); };
        for (const [label, fn] of [['action.cancel', () => finish(null)], ['action.confirm', () => finish(input ? field.value : true)]]) {
          const button = document.createElement('button'); button.className = 'sd-control'; globalThis.pluginBind?.(button,label); button.onclick = fn; footer.append(button);
        }
        dialog.append(heading, text); if (input) dialog.append(field); dialog.append(footer); document.body.append(dialog);
        dialog.oncancel = e => { e.preventDefault(); finish(null); }; dialog.showModal();SoDeckMotion.enterMotion(dialog); if (input) { field.focus(); field.select(); field.onkeydown = e => { if (e.key === 'Enter') finish(field.value); }; }
      });
    }
    async poll() {
      if (this.running || this.disposed || !this.visible) return;
      this.running = true;
      const epoch=this.contextEpoch;
      try {
        let result = await this.event({ action: 'readTasks' });
        const tasks = [...(result.tasks || [])];
        while(result.next!=null){result=await this.event({action:'readTasks',offset:result.next});tasks.push(...result.tasks);}
        if(this.disposed || epoch!==this.contextEpoch || !this.visible)return;
        const ids=new Set(tasks.map(t=>t.id));
        for(const cache of [this.last,this.rates,this.conflictAll])for(const id of cache.keys())if(!ids.has(id))cache.delete(id);
        const active = tasks.filter(t => !terminal(t.state));
        this.summary.textContent = active.length ? t('task.activeSummary',{count:active.length}, "文件任务 · {count} 项进行中") : t('task.totalSummary',{count:tasks.length}, "文件任务 · {count} 项");
        const positions=SoDeckMotion.captureMotion(this.body,'[data-batch]');
        const scroll=this.body.scrollTop;
        const focused=document.activeElement?.dataset.control;
        const before=new Map([...this.body.querySelectorAll('[data-batch]')].map(row=>{const fill=row._transfer?.meter.hidden?null:row.querySelector('.transfer-progress span');return [row.dataset.batch,{row,fill,current:row.dataset.current,target:Number(row.dataset.progress),progress:fill&&positions.has(row)?new DOMMatrix(getComputedStyle(fill).transform).a:NaN}];}));
        const ended=[];
        const fragments = Object.fromEntries(Object.keys(this.groups).map(key=>[key,[]]));
        for (const task of tasks) {
          const oldRow=before.get(task.id),row=oldRow?.row||document.createElement('section');
          if(!row._transfer){
            const title=document.createElement('div'),detail=document.createElement('div'),error=document.createElement('div'),actions=document.createElement('div'),meter=document.createElement('div'),fill=document.createElement('span');
            detail.className='transfer-detail';error.className='transfer-error';meter.className='transfer-progress';meter.setAttribute('role','progressbar');globalThis.pluginBind?.(meter,'transfer.progress','@aria-label');meter.append(fill);row.append(title,detail,meter,error,actions);row._transfer={title,detail,error,actions,meter,fill};
          }
          const {title,detail,error,actions,meter,fill}=row._transfer,operation=task.currentOperation,phase=operation?.transfer?.phase;
          row.className='transfer-item';row.dataset.batch=task.id;row.dataset.phase=task.state;row.dataset.current=operation?.id||task.current||'';delete row.dataset.progress;
          const commit=operation?.transfer?.commitState,bodyWritten=operation?.total!=null&&Number(operation.total)>0&&Number(operation.received)>=Number(operation.total);
          const phaseLabel=task.awaitingReceipt&&commit==='committed'?t("transfer.recording", {}, "文件已保存，正在确认结果记录"):!terminal(task.state)&&task.state==='running'&&phase?(phase==='transferring'&&bodyWritten?t("transfer.finishingRead", {}, "字节已传完，正在确认读取结束"):phases[phase]):labels[task.state]||task.state;
          title.textContent=phaseLabel+' · '+(kinds[task.kind]||task.kind)+(task.current?' · '+task.current:'');
          detail.textContent=t('task.summary',{completed:task.completed,failed:task.failed,skipped:task.skipped}, "成功 {completed} · 失败 {failed} · 跳过 {skipped}")+(operation?' · '+Math.round(Number(operation.received)/1024)+' KiB':'');
          if(!terminal(task.state)&&phase==='transferring'&&!bodyWritten){
            let sampler=this.rates.get(task.id);if(!sampler){sampler=new FileTransferRate();this.rates.set(task.id,sampler);}
            const rate=sampler.read(operation,performance.now()),remaining=operation.total==null?0:Math.max(0,Number(operation.total)-Number(operation.received));
            detail.textContent+=rate==null?t('task.ratePending', {}, " · 测速中"):' · '+(rate/1024).toFixed(1)+' KiB/s'+(rate>0&&remaining?t('task.remaining',{seconds:Math.ceil(remaining/rate)}, " · 当前文件约 {seconds} 秒"):'');
          }else this.rates.delete(task.id);
          const total=operation?.total==null?NaN:Number(operation.total),current=Number(operation?.received);
          meter.hidden=terminal(task.state)||!Number.isFinite(total)||total<=0||!Number.isFinite(current);
          if(meter.hidden)SoDeckMotion.cancelMotion(fill);
          if(!meter.hidden){
            const progress=Math.min(1,current/total);row.dataset.progress=String(progress);fill.style.transform='scaleX('+progress+')';
            meter.setAttribute('aria-valuemin','0');meter.setAttribute('aria-valuemax',String(total));meter.setAttribute('aria-valuenow',String(Math.min(current,total)));
          }
          error.textContent=faultText(task.error||task.lastError,task.lastFailure)||task.warning||'';error.hidden=!error.textContent;
          const controlsKey=JSON.stringify([task.state,task.awaitingReceipt,task.retryable,task.conflict,task.fileId,task.inputId]);
          if(row._controlsKey!==controlsKey){row._controlsKey=controlsKey;actions.replaceChildren();
          const command = async parameters => { const result=await this.event({ batchId: task.id, conflictId:task.conflict?.itemId, ...parameters });if(result.batchId)this.last.set(result.batchId,'queued'); await this.poll(); };
          const button = (label, fn) => { const b = document.createElement('button'); b.textContent = label; b.className = 'sd-control';b.dataset.control=task.id+'/'+label; b.onclick = () => Promise.resolve().then(fn).catch(e => this.message(e.message, true)); actions.append(b); };
          if (task.state === 'awaitingConflict') {
            const text = document.createElement('div'); text.textContent = task.conflict?.invalidName?t("conflict.invalidName", {}, "目标系统不支持此名称，请改名或跳过"):task.conflict?.typeConflict ? t("conflict.typeMismatch", {}, "同名条目类型不同") : t("conflict.exists", {}, "目标已有同名文件"); actions.append(text);
            const all = document.createElement('input'); all.type = 'checkbox';all.checked=this.conflictAll.get(task.id)||false;all.dataset.control=task.id+'/all';all.onchange=()=>this.conflictAll.set(task.id,all.checked); const label = document.createElement('label'); label.append(all, document.createTextNode(t("conflict.applyAll", {}, "应用到本批同类冲突"))); actions.append(label);
            for (const [choice, text] of [['replace', t("conflict.replace", {}, "覆盖")], ['keepBoth', t("conflict.keepBoth", {}, "保留两份")], ['skip', t("conflict.skip", {}, "跳过")], ['cancel', t("task.cancel", {}, "取消任务")]]) {
              if (!task.conflict?.allowedActions?.includes(choice)) continue;
              if(choice==='keepBoth'&&task.conflict?.invalidName)continue;
              button(text, () => command({ action: 'resolveConflict', choice, applyAll: all.checked }));
            }
            button(t("conflict.rename", {}, "改名"),async()=>{const name=await this.ask('conflict.renameTitle','conflict.newName',true,task.conflict?.name||'');if(name!=null)await command({action:'resolveConflict',choice:'rename',name});});
           } else if(task.awaitingReceipt){button(t("task.confirmContinue", {}, "确认并继续"),()=>command({action:'confirmBatch'}));button(t("task.cancel", {}, "取消任务"),()=>command({action:'cancelBatch'}));} else if (!terminal(task.state)) button(t("task.cancel", {}, "取消任务"), () => command({ action: 'cancelBatch' }));
          else {
            if (Number(task.retryable) > 0 && task.state !== 'needsReview') button(t("task.retryFailed", {}, "重试失败项"), () => command({ action: 'retryFailed' }));
            button(t("task.results", {}, "查看结果"),()=>this.showItems(task.id));
            if(task.kind==='download'&&task.fileId===this.fileId)button(t("action.reveal", {}, "打开所在目录"),()=>this.data('input.reveal',{inputId:task.inputId}));
            button(t("task.clear", {}, "清除记录"),()=>command({action:'clearBatch'}));
          }
          }
          const group=task.state==='completed'?'completed':['awaitingConflict','needsReview','failed','partial','cancelled'].includes(task.state)?'attention':'active';
          fragments[group].push(row);
          if(group==='attention'&&this.last.get(task.id)!==task.state)this.panel.open=true;
          if (terminal(task.state) && this.last.get(task.id) && !terminal(this.last.get(task.id))) {
            ended.push(task);
          }
          this.last.set(task.id, task.state);
        }
        for(const [key,{group,heading,list,label}] of Object.entries(this.groups)){
          const rows=fragments[key];group.hidden=!rows.length;heading.textContent=t('task.groupCount',{label:t(({attention:'task.needsAttention',active:'task.active',completed:'task.finished'})[key]),count:rows.length}, "{label} · {count} 项");
          rows.forEach((row,index)=>{if(list.children[index]!==row)list.insertBefore(row,list.children[index]||null);});
          while(list.children.length>rows.length)list.lastElementChild.remove();
        }
        if(focused)([...this.body.querySelectorAll('[data-control]')].find(e=>e.dataset.control===focused)||this.summary)?.focus({preventScroll:true});
        this.body.scrollTop=scroll;
        SoDeckMotion.settleMotion(this.body,positions,'[data-batch]');
        for(const row of SoDeckMotion.captureMotion(this.body,'[data-batch]').keys()){
          const old=before.get(row.dataset.batch);
          const fill=row.querySelector('.transfer-progress span'),progress=Number(row.dataset.progress);
          if(fill&&old?.current===row.dataset.current&&Number.isFinite(old.progress)&&progress!==old.target)SoDeckMotion.animateMotion(fill,[{transform:`scaleX(${old.progress})`},{transform:`scaleX(${progress})`}],'layout');
          else if(fill&&old?.current!==row.dataset.current)SoDeckMotion.cancelMotion(fill);
        }
        if(ended.length){const epoch=this.contextEpoch,failures=ended.filter(task=>task.state!=='completed');
          void this.refresh().catch(()=>{}).then(()=>{if(!this.disposed&&epoch===this.contextEpoch)this.message(ended.length>1?t('task.ended',{count:ended.length}, "{count} 项文件任务已结束")+(failures.length?t('task.attentionCount',{count:failures.length}, " · {count} 项需关注"):''):failures.length?(ended[0].error||ended[0].lastError||labels[ended[0].state]):ended[0].kind==='download'?t("transfer.downloaded", {}, "下载完成"):ended[0].kind==='upload'?t("transfer.uploaded", {}, "上传完成"):t("transfer.completed", {}, "文件任务完成"),failures.length>0);});}
      } catch (error) { if (!this.disposed) this.message(error.message, true); }
      finally { this.running = false; clearTimeout(this.timer); if (!this.disposed) this.timer = setTimeout(() => this.poll(), 350); }
    }
    async showItems(batchId) {
      const dialog=document.createElement('dialog');dialog.className='file-dialog';
      const list=document.createElement('div'),more=document.createElement('button'),close=document.createElement('button');
      globalThis.pluginBind?.(more,'action.more');globalThis.pluginBind?.(close,'action.close');let offset=0;
      const load=async()=>{const page=await this.event({action:'readItems',batchId,offset});for(const entry of page.entries){const row=document.createElement('p');row.textContent=`${entry.item.name} · ${({completed:t("task.completed", {}, "完成"),skipped:t("conflict.skip", {}, "跳过"),cancelled:t("task.cancelled", {}, "已取消"),unknown:t("transfer.unknown", {}, "结果待核对")}[entry.state]||t("task.failed", {}, "失败"))}${entry.error?' · '+faultText(entry.error,entry.failure):''}`;list.append(row);}more.disabled=!page.entries.length;offset=page.offset;};
      const finish=()=>{SoDeckMotion.exitMotion(dialog);dialog.close();dialog.remove();};
      close.onclick=finish;more.onclick=()=>load().catch(e=>this.message(e.message,true));dialog.oncancel=e=>{e.preventDefault();finish();};
      dialog.append(list,more,close);document.body.append(dialog);dialog.showModal();SoDeckMotion.enterMotion(dialog);await load();
    }
    visibility(visible) { this.visible = visible; if(!visible)this.invalidate();else void this.poll(); }
    invalidate() { this.contextEpoch++; this.rates.clear(); }
    dispose() { removeEventListener('sodeck:localeChanged',this.localeListener);this.disposed = true; this.rates.clear(); this.last.clear(); this.conflictAll.clear(); clearTimeout(this.timer); removeEventListener('sodeck:viewsClosed',this.closeListener); for(const resolve of this.closed.values())resolve({accepted:false});this.closed.clear(); }
  };
})();
