import {createSidebarReads} from './sidebar-read.js';
import {t} from './localization.js';
import {createRow,updateRow,paintDetail} from './task-view.js';
import {presentTask,preview} from './task-presentation.js';
import {createOutputReader} from './output-reader.js';
import {createEvidenceUsage} from './evidence-usage.js';
import {createConfigPopover} from './config-popover.js';
const $=id=>document.getElementById(id), pane=$('content');
const event=data=>sodeck.request('event',data);
let mounted=false,visible=false,ready=false,frozen=false,supported=false,epoch=0;
let pending=false,queued=false,manual=false,writing=false,round=0,known=-1n,wanted=-1n,retries=0,retryTimer,clock;
let snapshot,selected,returnPosition,config,observer,selection=0,previewing=false,initial=true;
const rows=new Map(),previews=new Map(),inView=new Set(),animations=new Set();
const owner=()=>mounted && supported && visible && ready && !frozen?epoch:null;
const read=createSidebarReads(owner);
const usage=createEvidenceUsage({owner,read});
function setText(el,value){value=String(value ?? '');if(el.textContent!==value)el.textContent=value;}
function mergeTask(previous,next){
  if(!previous || previous.taskId!==next.taskId)return next;
  if(previous.input && !next.input && previous.revision===next.revision)return previous;
  if(BigInt(previous.revision || '0')>BigInt(next.revision || '0'))return previous;
  return {...next,input:next.input ?? previous.input,directory:next.directory ?? previous.directory,file:next.file ?? previous.file,evidence:{...next.evidence,path:next.evidence?.path ?? previous.evidence?.path}};
}
const chronological=tasks=>[...tasks].sort((a,b)=>(a.createdAt||0)-(b.createdAt||0) || a.taskId.localeCompare(b.taskId));
function notice(value){setText($('notice'),value);$('notice').hidden=!value;}
function animate(el,offset=4) {
  if(owner()===null || matchMedia('(prefers-reduced-motion: reduce)').matches)return;
  const value=el.animate([{opacity:.5,transform:'translateY('+offset+'px)'},{opacity:1,transform:'none'}],{duration:180,easing:'cubic-bezier(.16,1,.3,1)'});
  animations.add(value);value.finished.catch(()=>{}).finally(()=>animations.delete(value));
}
function stopAnimations(){for(const value of animations)value.cancel();animations.clear();}
function theme(tokens){for(const [key,value]of Object.entries(tokens || {}))document.documentElement.style.setProperty(key==='color-scheme'?key:'--'+key,value);}
function belongs(task){return task && task.runId===snapshot?.runId && task.targetId===snapshot?.targetId;}
function accept(task) {
  if(!selected || task.taskId!==selected.taskId || !belongs(task))return;
  selected=mergeTask(selected,task);paintDetail(presentTask(selected,Date.now()));reader.update(selected);
}
const reader=createOutputReader({request:read,valid:()=>selected?owner():null,belongs});
function closeDetail(restore=false) {
  selection++;reader.close();selected=null;$('detail').hidden=true;$('overview').hidden=false;$('evidence-details').open=false;
  for(const row of rows.values())row.button.removeAttribute('aria-current');
  if(restore) {
    const row=rows.get(returnPosition?.taskId),button=row?.button;
    pane.scrollTop=returnPosition?.scrollTop || 0;
    if(button?.isConnected) {pane.scrollTop+=button.getBoundingClientRect().top-returnPosition.top;button.focus({preventScroll:true});}
    else $('refresh').focus({preventScroll:true});
    animate($('overview'),-4);
  } else pane.scrollTop=0;
  returnPosition=null;
}
function reset() {
  config?.close(false,false);closeDetail();previews.clear();inView.clear();observer?.disconnect();
  for(const row of rows.values())row.li.remove();rows.clear();initial=true;$('new-tasks').hidden=true;usage.close();
}
function anchor() {
  const top=pane.getBoundingClientRect().top;
  for(const [id,row]of rows)if(row.li.getBoundingClientRect().bottom>top)return {id,top:row.li.getBoundingClientRect().top};
}
function render(data) {
  if(typeof data?.runId!=='string' || !data.runId || typeof data.targetId!=='string' || !data.targetId || !data.target)throw new Error(t("ui.target.state.snapshot.is.invalid.refresh.to.retry",{},"目标状态快照无效，请刷新。"));
  const changed=snapshot && (data.runId!==snapshot.runId || data.targetId!==snapshot.targetId);
  if(changed)reset();
  const previous=new Map((snapshot?.tasks || []).map(task=>[task.taskId,task]));
  const tasks=chronological((data.tasks || []).map(task=>changed?task:mergeTask(previous.get(task.taskId),task)));
  const position=!selected?anchor():null, scroll=pane.scrollTop, bottom=pane.scrollHeight-pane.clientHeight-scroll<48;
  const added=tasks.some(task=>!rows.has(task.taskId)),entering=[],mayEnter=!initial && !selected && bottom,now=Date.now();
  snapshot={...data,tasks};config.update(data.endpoint);
  const target=data.target.descriptor,error=data.target.error,availability={get ready(){return t("ui.connected",{},"已连接");},get disconnected(){return t("ui.disconnected",{},"已断开");},get closing(){return t("ui.closing",{},"正在关闭");},get stale(){return t("ui.connection.expired",{},"连接已失效");},get unavailable(){return t("ui.unavailable",{},"暂不可用");}}[data.target.availability] || t("ui.unknown.state",{},"状态未知");
  setText($('server'),target?target.name || target.endpoint:error?t("ui.target.information.unavailable",{},"目标信息暂不可用"):t("ui.server.not.connected",{},"服务器未连接"));
  setText($('connection'),availability);$('connection').dataset.ready=String(data.target.availability==='ready');
  setText($('server-detail'),error?t("ui.target.information.read.failed",{},"目标信息读取失败：")+(error.message || error.code):target?(target.username || t("ui.account.not.provided",{},"账号未提供"))+'@'+target.endpoint+(data.target.targetSource==='lastConnected'?t("ui.last.connection.information",{}," · 最后连接信息"):''):t("ui.connect.a.server.in.sodeck",{},"请在 SoDeck 中连接服务器。"));
  setText($('service'),error?t("ui.target.information.read.failed",{},"目标信息读取失败：")+(error.message || error.code):data.service==='ready'?'':data.service);$('service').hidden=!error && data.service==='ready';
  setText($('directory'),data.evidenceDirectory);
  const ids=new Set(tasks.map(task=>task.taskId));
  for(const [id,row]of rows)if(!ids.has(id)){observer?.unobserve(row.li);row.li.remove();rows.delete(id);previews.delete(id);inView.delete(id);}
  tasks.forEach((task,index)=>{
    let row=rows.get(task.taskId);
    if(!row){row=createRow(task.taskId,selectTask,cancel);rows.set(task.taskId,row);observer?.observe(row.li);if(mayEnter && entering.length<4)entering.push(row.li);}
    if($('tasks').children[index]!==row.li)$('tasks').insertBefore(row.li,$('tasks').children[index] || null);
    updateRow(row,presentTask(task,now),previews.get(task.taskId));if(selected?.taskId===task.taskId)row.button.setAttribute('aria-current','true');
  });
  $('empty').hidden=Boolean(tasks.length);
  const active=tasks.filter(task=>!task.done).length,total=Math.max(data.recordCount ?? tasks.length,tasks.length);
  setText($('task-count'),(total>tasks.length?t('tasks.showing',{shown:tasks.length,total},'显示 {shown} / {total} 条'):t('tasks.count',{count:tasks.length},'{count} 条操作'))+(active?t('tasks.active',{count:active},' · {count} 条进行中'):''));
  if(selected) {
    const task=tasks.find(task=>task.taskId===selected.taskId);
    if(task)selected=mergeTask(selected,task);
    paintDetail(presentTask(selected,Date.now()));reader.update(selected);
  } else if(initial || bottom) {
    pane.scrollTop=pane.scrollHeight;$('new-tasks').hidden=true;initial=false;
  } else {
    const row=rows.get(position?.id);pane.scrollTop=row?scroll+row.li.getBoundingClientRect().top-position.top:scroll;
    if(added)$('new-tasks').hidden=false;
  }
  for(const el of entering){const box=el.getBoundingClientRect(),viewport=pane.getBoundingClientRect();if(box.bottom>viewport.top && box.top<viewport.bottom)animate(el,0);}
}
function selectTask(id,button) {
  const task=snapshot?.tasks.find(value=>value.taskId===id);if(!task)return;
  if(owner()===null)return;
  notice('');
  config.close(false,false);$('server-info').open=false;usage.close();
  returnPosition={taskId:id,scrollTop:pane.scrollTop,top:button.getBoundingClientRect().top};
  selection++;reader.close();selected=task;$('overview').hidden=true;$('detail').hidden=false;$('new-tasks').hidden=true;
  paintDetail(presentTask(task,Date.now()));pane.scrollTop=0;$('detail-close').focus({preventScroll:true});reader.open(task);animate($('detail'),4);
  tick();
  void refresh(false,true);
}

// Keep duration labels live without asking the plugin or repainting a log.
function tick(){
  clearTimeout(clock);
  if(owner()===null)return;
  const tasks=selected?[selected]:snapshot?.tasks.filter(t=>inView.has(t.taskId)) || [];
  const now=Date.now();
  let running=false;
  for(const task of tasks){
    if(task.done)continue;
    running=true;
    const model=presentTask(task,now);
    if(selected && model.file)setText($('file-summary'),model.file.summary);
    else setText(selected?$('detail-time'):rows.get(task.taskId).duration,model.durationLabel);
  }
  if(running)clock=setTimeout(tick,1000);
}

async function loadPreviews(){
  if(previewing || owner()===null || !snapshot || selected || pending || writing)return;
  const context=owner(),seq=selection,ticket=round;
  const candidates=snapshot.tasks.filter(task=>task.kind==='exec' && inView.has(task.taskId) &&
    (!previews.has(task.taskId) || previews.get(task.taskId).bytes!==task.outputInfo?.savedBytes));
  if(!candidates.length)return;
  previewing=true;
  // One preview at a time leaves the other slot available for a root or user read.
  try{
    for(const task of candidates.slice(0,4)){
      const id=task.taskId,bytes=task.outputInfo?.savedBytes;
      const current=()=>context===owner() && seq===selection && ticket===round && !selected && inView.has(id) &&
        snapshot.tasks.some(t=>t.taskId===id && t.outputInfo?.savedBytes===bytes);
      if(!current() || pending || writing)break;
      let cached;
      try{
        const value=await read({action:'task',taskId:id,tail:true},current);
        if(!current())break;
        if(!belongs(value) || value.taskId!==id || !value.output)throw new Error('invalidTask');
        cached={text:preview(value.output),bytes};
      }catch{
        if(!current())break;
        cached={text:previews.get(id)?.text || t("ui.preview.could.not.be.read.refresh.to.retry",{},"预览读取失败，请刷新重试。"),bytes,failed:true};
      }
      previews.set(id,cached);
      updateRow(rows.get(id),presentTask(snapshot.tasks.find(t=>t.taskId===id),Date.now()),cached);
    }
  }finally{
    previewing=false;
    void loadPreviews();
  }
}

const delays=[250,1000,3000];
function stale(error,detail){
  notice((detail?t("ui.task.state.read.failed",{},"任务状态读取失败："):'')+(error.message || error));
  setText($('freshness'),detail?t("ui.task.facts.may.be.stale",{},"任务事实可能已过期"):t("ui.state.may.be.stale",{},"状态可能已过期"));
  $('freshness').hidden=false;
  setCancelAvailability(false);
  if(retries>=delays.length || ['invalidParams','staleContext','surfaceClosed','taskNotFound','resourceLimit'].includes(error.data?.code ?? error.code))return;
  retryTimer=setTimeout(()=>void refresh(),delays[retries++]);
}
function setCancelAvailability(available){
  $('detail-cancel').disabled=!available;
  for(const row of rows.values())row.stop.disabled=!available;
}
async function refresh(force=false,detailOnly=false){
  if(owner()===null)return;
  clearTimeout(retryTimer);
  if(force){manual=true;retries=0;}
  if(!$('freshness').hidden)detailOnly=false;
  if(pending || writing){queued=true;return;}
  pending=true;
  const context=owner(),ticket=round,requested=wanted,explicit=manual;
  const current=()=>context===owner() && ticket===round;
  manual=queued=false;
  let facts=false;
  try{
    let result;
    if(!detailOnly || explicit){
      if(explicit){
        for(const [id,entry] of previews)if(entry.failed)previews.delete(id);
        await event({action:'refreshTarget',force:true});
      }
      if(!current())return;
      result=await read({action:'snapshot'},current);
      if(!current())return;
      if(result.needsObservation && !explicit){
        await event({action:'refreshTarget'});
        if(!current())return;
        result=await read({action:'snapshot'},current);
        if(!current())return;
      }
      if(!result?.runId || !result.targetId || !result.target || !Array.isArray(result.tasks) || typeof result.changeRevision!=='string' ||
        !/^(0|[1-9][0-9]{0,19})$/.test(result.changeRevision) || BigInt(result.changeRevision)<known)
        throw new Error(t("ui.target.state.snapshot.is.invalid.refresh.to.retry",{},"目标状态快照无效，请刷新。"));
    }
    let detail;
    const seq=selection;
    if(selected && (!result || belongs(result))){
      const id=selected.taskId,row=result?.tasks.find(t=>t.taskId===id);
      if(explicit || !selected.input || (row?BigInt(row.revision)>BigInt(selected.revision):!selected.done)){
        facts=true;
        try {
          detail=await read({action:'task',taskId:id,outputMode:'none'},()=>current() && seq===selection);
          if(seq===selection && (!belongs(detail) || detail.taskId!==id))
            throw new Error(t("ui.target.state.snapshot.is.invalid.refresh.to.retry",{},"目标状态快照无效，请刷新。"));
        }catch(error){if(seq===selection)throw error;}
      }
    }
    if(!current())return;
    if(result){
      render(result);
      known=BigInt(result.changeRevision);
      if(result.needsObservation || known<requested)throw new Error(t("ui.state.may.be.stale",{},"状态可能已过期"));
    }
    if(detail && seq===selection)accept(detail);
    if(result && !$('freshness').hidden){notice('');$('freshness').hidden=true;}
    setCancelAvailability(true);
    retries=0;
  }catch(error){
    if(current())stale(error,facts);
  }finally{
    pending=false;
    if(owner()!==null){
      tick();
      if(queued || wanted>requested && wanted>known)void refresh();
      else void loadPreviews();
    }
  }
}
async function cancel(id,button) {
  const task=selected?.taskId===id?selected:snapshot?.tasks.find(task=>task.taskId===id);
  if(!task || owner()===null || writing || !$('freshness').hidden)return;
  const context=owner();
  writing=true;round++;setCancelAvailability(false);
  try{
    const result=await event({action:'cancel',taskId:id});
    if(context===owner()){
      if(result.result)accept(result.result);
      notice(result.cancelRequested?t("ui.cancellation.requested.waiting.for.the.actual.remote.result",{},"已请求取消，等待远端实际结果。"):t("ui.operation.is.finalizing.or.finished.check.its.actual.result",{},"操作已进入收尾或结束，请查看实际结果。"));
    }
  }catch(error){if(context===owner())notice(error.message || String(error));}
  finally{
    writing=false;
    if(context===owner())setCancelAvailability(true);
    if(context===owner() || queued)void refresh();
  }
}
$('detail-close').onclick=()=>{closeDetail(true);tick();void loadPreviews();};
$('detail-cancel').onclick=()=>cancel(selected?.taskId,$('detail-cancel'));
$('refresh').onclick=()=>void refresh(true);
$('new-tasks').onclick=()=>{pane.scrollTop=pane.scrollHeight;$('new-tasks').hidden=true;};
pane.addEventListener('scroll',()=>{if(pane.scrollHeight-pane.clientHeight-pane.scrollTop<48)$('new-tasks').hidden=true;},{passive:true});
$('reveal').onclick=async()=>{
  const context=owner();if(context===null)return;
  try{await sodeck.request('data',{op:'pluginData',action:'reveal',relative:['evidence']});}
  catch(error){if(context===owner())notice(error.message || String(error));}
};
const motion=matchMedia('(prefers-reduced-motion: reduce)');
function suspend(){
  epoch++;queued=manual=false;retries=0;
  clearTimeout(clock);clearTimeout(retryTimer);reader.suspend();usage.close();
  observer?.disconnect();inView.clear();config?.stop();stopAnimations();
}
function resume(){
  if(owner()===null)return;
  for(const row of rows.values())observer.observe(row.li);
  reader.resume();void refresh();
}
function release(){
  mounted=ready=visible=false;suspend();
  config?.destroy();config=null;observer=null;
  reset();snapshot=undefined;known=wanted=-1n;
  motion.removeEventListener('change',stopAnimations);
}
addEventListener('sodeck:mount',({detail})=>{
  if(mounted)release();
  epoch++;mounted=true;visible=detail.visible!==false;frozen=ready=false;theme(detail.tokens);
  supported=detail.capabilities?.viewRead===true && detail.capabilities?.viewChanged===true;
  motion.addEventListener('change',stopAnimations);
  config=createConfigPopover({request:event,host:(method,params)=>sodeck.request(method,params),owner});
  observer=new IntersectionObserver(entries=>{
    if(owner()===null)return;
    for(const entry of entries){
      const id=entry.target.dataset.taskId;if(rows.get(id)?.li!==entry.target)continue;
      if(entry.isIntersecting)inView.add(id);else inView.delete(id);
    }
    tick();void loadPreviews();
  },{root:pane});
  if(!supported)notice(t("ui.updateCore",{},"请更新 SoDeck 核心后重新打开侧栏。"));
  usage.render();config.settings(detail.settings);sodeck.prepared(true);
});
addEventListener('sodeck:surfaceReady',()=>{if(mounted && !ready){ready=true;resume();}});
addEventListener('sodeck:resumed',()=>{if(owner()!==null){retries=0;void refresh();}});
addEventListener('sodeck:viewChanged',({detail})=>{
  const revision=BigInt(detail.revision);
  if(!mounted || revision<=known || revision<=wanted)return;
  wanted=revision;
  if(!pending)void refresh();
});
addEventListener('sodeck:localeChanged',()=>{
  stopAnimations();usage.render();
  if(mounted && !supported)notice(t("ui.updateCore",{},"请更新 SoDeck 核心后重新打开侧栏。"));
  if(owner()===null)return;
  if(snapshot)render(snapshot);config?.localize();reader.localize();
});
addEventListener('sodeck:themeChanged',({detail})=>{stopAnimations();config?.finishMotion();theme(detail.tokens);});
addEventListener('sodeck:settingsChanged',({detail})=>config?.settings(detail.settings));
addEventListener('sodeck:visibilityChanged',({detail})=>{
  if(!mounted || visible===detail.visible)return;
  visible=detail.visible;
  if(visible)resume();else suspend();
});
addEventListener('sodeck:flush',({detail})=>{
  if(!mounted)return;
  if(detail.freeze && !frozen){frozen=true;suspend();}
  sodeck.flushed(detail.id);
});
addEventListener('sodeck:transferCancelled',()=>{if(frozen){frozen=false;resume();}});
addEventListener('sodeck:contextChanged',release);
addEventListener('sodeck:unmount',release);
