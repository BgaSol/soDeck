import {viewRefresh} from './view-refresh.js';
import {t,htmlT} from './localization.js';
import {createLogClient,decode} from './logs-client.js';
import {createLogRenderer} from './logs-renderer.js';
import {createLogRangeForm} from './logs-range.js';
const $=id=>document.getElementById(id);
export function installLogPage(releaseIncumbent=()=>{}) {
  const ranges=createLogRangeForm(document);
  let active=false,enabled=false,visible=true,frozen=false,epoch=0,state={},snapshot={},autoOpened=false,flush,renderer,client,composing=false,exporting=false,cancelExport=false,selected,queryVersion=0,detailVersion=0,rangeVersion=0,restored=false,restoring=false,submitting=false,queryTimer,paintingTimer,hold;
  const localTime=value=>new Date(value).toLocaleString(sodeck.locale.language,{hour12:false});
  const notice=message=>{$('log-notice').textContent=message||'';$('log-notice').hidden=!message;};
  const valid=()=>active&&enabled&&!frozen;
  const showing=()=>valid()&&visible&&!!client;
  const safe=fn=>{const current=epoch;return Promise.resolve().then(fn).catch(e=>{if(active&&current===epoch)notice(e.message);});};
  const conditions=()=>({query:$('log-query').value,only:$('log-only').checked,levels:$('log-level').value?[$('log-level').value]:[],sources:$('log-source').value?[$('log-source').value]:[]});
  const controls=()=>{for(const element of $('logs').querySelectorAll('button,input,select'))element.disabled=!valid();for(const id of ['log-range','log-from','log-to','log-at','log-read-custom','log-read-at','log-reload','log-search-history','log-resume-search','log-latest','log-earlier','log-later','log-previous'])$(id).disabled=!valid()||submitting;$('log-source').disabled=!valid()||state.source?.tty;$('log-export').disabled=!valid()||exporting;$('log-export-cancel').hidden=!exporting;$('log-stop').hidden=!state.active;$('log-search-history').hidden=!conditions().query;$('log-resume-search').hidden=!state.coverage?.resumeBefore||state.active;$('log-previous').hidden=!state.hasPrevious;};
  const theme=tokens=>{for(const [key,value]of Object.entries(tokens||{}))document.documentElement.style.setProperty('--'+key,value);document.documentElement.style.colorScheme=tokens?.['color-scheme']||'light';};
  async function submitRange(action,resume=false){
    if(!valid()||submitting)return;
    let next=action==='logs.latest'?{kind:'latest'}:ranges.read();
    if(action==='logs.search'&&next.kind==='latest')next={kind:'recent',seconds:86400};
    const filter=conditions(),current=epoch,version=++rangeVersion;
    const live=()=>current===epoch&&version===rangeVersion&&valid();
    submitting=true;controls();
    try{
      if(action==='logs.search')await protect();
      if(action==='logs.latest'){
        clearTimeout(queryTimer);queryVersion++;await hold;
        if(!live())return;
        if(JSON.stringify(filter)!==JSON.stringify(state.conditions))await client.command('logs.query',{conditions:filter});
      }
      if(!live())return;
      if(action==='logs.latest')await client.command(action);
      else await client.intent(action,{range:next,...(action==='logs.search'?{conditions:filter,resume}:{})});
      if(!live())return;
      if(action==='logs.open'){ranges.accept(next);$('log-detail').hidden=true;selected=undefined;}
      else ranges.restore(next);
      notice('');await sync.refresh();
    }finally{if(current===epoch&&version===rangeVersion){submitting=false;controls();}}
  }
  const open=()=>submitRange('logs.open');
  async function protect(){if(!valid()||!state.following)return hold;renderer?.hold();state={...state,following:false};hold=client.command('logs.hold',{revision:state.revision}).then(()=>sync.refresh()).finally(()=>hold=null);return hold;}
  function schedule(){if(paintingTimer||!showing())return;paintingTimer=setTimeout(()=>{paintingTimer=null;void safe(()=>renderer?.paint(client,state,$('log-show-source').checked));},30);}
  async function query(){if(composing||!valid())return;const version=++queryVersion;await protect();if(version!==queryVersion)return;await client.command('logs.query',{conditions:conditions()});await sync.refresh();}
  function coverageText(){const c=state.coverage||{};if(c.searched){const checked=c.checkedFrom?t("ui.checked.value.value",{p0:(localTime(c.checkedFrom)),p1:(localTime(c.to))}," · 已检查 {p0}–{p1}"):'';return(c.state==='complete'?t("ui.searched.readable.logs.in.the.selected.time.range",{},"已搜索所选时段内当前可读日志"):c.state==='reading'?t("ui.searching.history",{},"正在搜索历史"):t("ui.search.incomplete",{},"搜索未完成"))+checked;}if(c.reason)return c.reason;return c.state==='waiting'?t("ui.waiting.to.read",{},"等待读取"):'';}
  const sync=viewRefresh(showing,async current=>{
      const answer=await client.read({op:'status'});if(!current())return;const old=state;state=answer;client.update(state);controls();
      const source=state.source||snapshot;const chips=$('log-conditions');chips.replaceChildren();for(const [label,value,key]of [[t("ui.level",{},"级别"),conditions().levels[0],'log-level'],[t("ui.source",{},"来源"),conditions().sources[0],'log-source'],[t("ui.matches.only",{},"只看匹配"),conditions().only,'log-only']]){if(!value)continue;const button=document.createElement('button');button.className='log-filter-chip';button.textContent=label+(key==='log-only'?'':'：'+value)+t("ui.clear",{}," · 清除");button.onclick=()=>{if(key==='log-only')$(key).checked=false;else $(key).value='';void safe(query);};chips.append(button);}chips.hidden=!chips.childElementCount;$('title').textContent=(source.name||snapshot.name||t("ui.container",{},"容器"))+t("ui.logs.2",{}," · 日志");$('state').textContent=source.status==='running'?t("ui.running.2",{},"运行中"):source.status==='exited'?t("ui.stopped",{},"已停止"):source.status||'';$('log-origin-label').textContent=`${snapshot.context?.serverId||source.context?.serverId||''} · ${source.engine?.name||'Engine'} · ${source.endpoint||snapshot.endpoint||''}`;
      $('log-status').textContent=state.loading?t("ui.connecting.to.logs",{},"正在连接日志"):state.receiving?(state.following?t("ui.following",{},"正在跟随"):t("ui.receiving.reading.position.held",{},"持续接收 · 阅读位置已固定")):state.active?t("ui.reading.history",{},"正在读取历史"):t("ui.reading.loaded.logs",{},"阅读已加载日志");
      $('log-matches').textContent=conditions().query?t('logs.matchCount',{count:state.matches||0},'已加载日志：{count} 条匹配'):'';
      $('log-scope').textContent=t('logs.resultCount',{count:state.total||0,loaded:state.windowTotal||0},'{count} 条结果 / {loaded} 条已加载')+(state.first?` · ${localTime(state.first)}–${localTime(state.last)}`:'');$('log-coverage').textContent=coverageText();
      const selectedRange=state.selection;$('log-selected-range').textContent=selectedRange?.from?t("ui.selected.range.value.value",{p0:(localTime(selectedRange.from)),p1:(localTime(selectedRange.to))},"所选时段 {p0}–{p1}"):t("ui.latest.readable.output",{},"最新可读输出");
      $('log-latest').hidden=state.following&&state.mode==='latest';$('log-latest').textContent=!state.countKnown?t("ui.new.logs.back.to.latest",{},"有新日志 · 回到最新"):state.newCount?t('logs.newCount',{count:state.newCount},'{count} 条新日志 · 回到最新'):t("ui.back.to.latest",{},"回到最新");
      $('log-empty').hidden=(state.total||0)>0;$('log-empty').textContent=state.loading||state.active?t("ui.reading.logs",{},"正在读取日志…"):state.error?t("ui.log.reading.incomplete.check.the.message.and.retry",{},"日志读取未完成，请查看提示并重试"):conditions().query?t("ui.no.matches.in.loaded.logs.search.history.or.change",{},"已加载日志中没有匹配，可搜索历史或调整条件"):t("ui.no.readable.stdout.stderr.logs.try.another.time.range",{},"当前没有可读取的 stdout/stderr 日志，可选择其他时段；只写入文件的应用日志不在此处读取");
      $('log-earlier').hidden=!state.windowTotal;$('log-later').hidden=!state.windowTotal||state.mode==='latest';$('log-last-output').hidden=!state.last;$('log-last-output').textContent=state.last?t("ui.last.output",{},"最后输出：")+localTime(state.last):'';
      if(state.error)notice(state.error);else if(old.error)notice('');
      if(!restored&&state.ready){
        restored=true;const nav=state.navigation;
        if(nav?.version===2){
          restoring=true;
          try{
            if(nav.range)ranges.restore(nav.range);
            $('log-query').value=nav.query?.query||'';$('log-only').checked=!!nav.query?.only;$('log-level').value=nav.query?.levels?.[0]||'';$('log-source').value=nav.query?.sources?.[0]||'';$('log-wrap').checked=nav.wrap!==false;$('log-show-source').checked=!!nav.showSource;$('log-viewport').classList.toggle('no-wrap',!$('log-wrap').checked);
            await renderer.paint(client,state,$('log-show-source').checked);if(!current())return;if(nav.anchor?.id)renderer.jump(nav.anchor.id,nav.anchor.pixel);
          }finally{if(current())restoring=false;}
        }
      }
      if(state.focusTime&&state.focusTime!==old.focusTime){await renderer.paint(client,state,$('log-show-source').checked);if(!current())return;const target=await client.read({op:'locateTime',at:state.focusTime});if(!current())return;if(target)renderer.jump(target.id);}
      if(!state.ready&&!state.targetBusy&&state.targetState==='ready'&&!submitting&&!autoOpened){
        autoOpened=true;
        void safe(open);
      }else if(!state.ready&&state.targetError)notice(state.targetError);
      else if(state.revision!==old.revision||state.following!==old.following||!$('log-lines').childElementCount)schedule();
      return answer.changeRevision;
  },error=>notice(error.message));
  function suspend(){
    sync.invalidate();clearTimeout(paintingTimer);paintingTimer=null;
    renderer?.hold();restoring=false;detailVersion++;
  }
  async function remember(){if(!valid()||restoring)return;const local=epoch;await hold;if(local!==epoch)return;await client.command('logs.navigation',{state:{version:2,anchor:renderer.anchor(),query:conditions(),wrap:$('log-wrap').checked,showSource:$('log-show-source').checked,range:ranges.value}});}
  async function detail(id){await protect();selected=id;const version=++detailVersion;const result=await client.detail(id);if(version!==detailVersion||!active)return;$('log-detail').hidden=false;$('log-detail-time').textContent=(result.time?t("ui.log.time",{},"日志时间 ")+localTime(result.time):t("ui.received.time",{},"接收时间 ")+localTime(result.receivedAt))+' · '+result.source+(result.incomplete?t("ui.partially.retained",{}," · 未完整保留"):'');$('log-detail-raw').textContent=result.raw;$('log-copy').textContent=result.incomplete?t("ui.copy.retained.portion",{},"复制已保留部分"):t("ui.copy.original.text",{},"复制原文");$('log-json').hidden=true;try{$('log-detail-json').textContent=JSON.stringify(JSON.parse(result.time?result.raw.replace(/^\S+\s/,''):result.raw),null,2);$('log-json').hidden=false;}catch{}$('log-detail-close').focus();renderer.reflow();schedule();}
  async function navigate(direction){await protect();const next=await client.read({op:'navigate',record:selected??null,direction});if(next){selected=next.id;renderer.jump(next.id);schedule();}}
  const search=(resume=false)=>submitRange('logs.search',resume);
  async function exportLogs(){if(exporting)return;const current=epoch,exportClient=client;await protect();exporting=true;cancelExport=false;controls();let exportToken,id;try{
      const frozen=await client.command('logs.export.begin',{...($('log-export-one').checked&&selected?{record:selected}:{}),context:$('log-export-context').checked,get header(){return t("ui.sodeck.docker.logs.exported.retained.results.this.is.not",{},"SoDeck Docker 日志\n导出的是当前保留结果；不代表容器全部历史。");}});exportToken=frozen.token;
      const response=await sodeck.request('data',{op:'contentExport',action:'begin',requestId:crypto.randomUUID(),name:(state.source?.name||'container').replace(/[\\/:*?"<>|]/g,'_')+'-logs.txt',byteLength:String(frozen.length)});id=response.id;
      let status;do{if(cancelExport||!active||current!==epoch)throw Error(t("ui.export.cancelled",{},"导出已取消"));await new Promise(r=>setTimeout(r,150));status=await sodeck.request('data',{op:'contentExport',action:'status',id});}while(status.state==='waitingInput');if(status.state==='cancelled')return;if(status.state!=='receiving')throw Error(status.error||t("ui.export.not.ready",{},"导出未就绪"));
      let offset=0;while(offset<frozen.length){if(cancelExport||!active)throw Error(t("ui.export.cancelled",{},"导出已取消"));const page=await client.read({op:'export',token:exportToken,offset}),bytes=decode(page.dataBase64);if(page.nextOffset!==offset+bytes.length||!bytes.length)throw Error(t("ui.log.export.pages.are.not.contiguous",{},"日志导出页不连续"));const request={op:'contentExport',action:'append',id,offset:String(offset),data:[...bytes]};let result;for(let retry=0;retry<3;retry++){try{result=await sodeck.request('data',request);break;}catch(e){if(retry===2)throw e;}}if(result.state==='failed')throw Error(result.error);offset=page.nextOffset;$('log-export-progress').textContent=t("ui.export.value",{p0:(Math.round(offset/frozen.length*100))},"导出 {p0}%");}
      const finished=await sodeck.request('data',{op:'contentExport',action:'finish',id});if(finished.state!=='completed')throw Error(finished.error||t("ui.export.incomplete",{},"导出未完成"));notice(t("ui.logs.exported",{},"日志已导出"));
    }catch(e){if(id)await sodeck.request('data',{op:'contentExport',action:'cancel',id}).catch(()=>{});if(current===epoch)notice(e.message);}finally{if(exportToken&&current===epoch&&valid())await exportClient.command('logs.export.end',{token:exportToken}).catch(()=>{});if(current===epoch){exporting=false;controls();$('log-export-progress').textContent='';}}}
  function stop(){active=false;enabled=false;epoch++;queryVersion++;rangeVersion++;submitting=false;hold=flush=null;sync.reset();clearTimeout(queryTimer);clearTimeout(paintingTimer);queryTimer=paintingTimer=null;renderer?.dispose();renderer=null;client?.dispose();client=null;cancelExport=true;detailVersion++;}
  addEventListener('sodeck:mount',e=>{if(e.detail.data.kind!=='logs'){stop();return;}releaseIncumbent();stop();active=true;enabled=false;frozen=!!e.detail.readOnly;visible=e.detail.visible!==false;snapshot=e.detail.data;state=snapshot.logCapture||{};restored=restoring=autoOpened=exporting=composing=false;submitting=false;selected=undefined;ranges.restore({kind:'latest'});theme(e.detail.tokens);$('log-timezone').textContent=t('logs.timezone',{zone:Intl.DateTimeFormat().resolvedOptions().timeZone},'时间按 {zone} 显示与输入');$('logs').hidden=false;document.body.classList.add('logs-page');$('log-detail').hidden=true;$('log-query').value='';$('log-level').value='';$('log-source').value='';$('log-only').checked=false;$('log-wrap').checked=true;notice('');
    if(!e.detail.capabilities?.viewRead||!e.detail.capabilities?.viewChanged){controls();notice(t("ui.requiresViewChanges",{},"此 Docker 版本需要支持只读页面查询和变化通知的核心，请升级 SoDeck 后重启"));sodeck.prepared(true);return;}
    client=createLogClient(valid,showing);renderer=createLogRenderer($('log-viewport'),$('log-lines'),id=>void safe(()=>detail(id)),id=>void safe(async()=>{await protect();await client.command('logs.context',{record:id});await sync.refresh();}));renderer.reset();controls();sodeck.prepared(true);});
  const lifecycle=(name,fn)=>addEventListener('sodeck:'+name,e=>{if(!active)return;e.stopImmediatePropagation();void safe(()=>fn(e.detail));});
  lifecycle('viewChanged',sync.changed);
  lifecycle('resumed',sync.refresh);
  lifecycle('surfaceReady',async()=>{if(!client)return;const local=epoch;await sodeck.request('event',{action:'resumeInput'});if(local!==epoch)return;enabled=true;frozen=false;controls();await sync.refresh();});
  lifecycle('localeChanged',()=>{renderer?.reflow();schedule();void sync.refresh();});
  lifecycle('visibilityChanged',e=>{visible=e.visible!==false;suspend();if(visible){void sync.refresh();schedule();}});lifecycle('themeChanged',e=>{theme(e.tokens);renderer?.reflow();schedule();});
  lifecycle('connectionChanged',()=>{suspend();void sync.refresh();});
  lifecycle('contextChanged',()=>{suspend();sync.reset();rangeVersion++;submitting=false;controls();notice(t("ui.connection.changed.old.logs.are.retained.the.original.engine",{},"连接已变化，保留旧日志；恢复前将核对原 Engine 和容器"));void sync.refresh();});
  lifecycle('flush',async e=>{if(exporting||submitting){sodeck.flushed(e.id,exporting?t("ui.logs.are.being.exported.finish.or.cancel.before.moving",{},"日志正在导出，请完成或取消后移动"):t("ui.log.range.request.is.being.submitted.move.the.page",{},"日志范围请求正在提交，请稍后再移动"));return;}
    if(composing){sodeck.flushed(e.id,t('ui.finish.composing.text.before.moving',{},'请完成输入法组合后移动'));return;}
    flush=e;
    clearTimeout(queryTimer);
    suspend();
    const saved=remember();
    frozen=true;controls();
    try{
      await saved;
      if(flush!==e)return;
      frozen=!!e.freeze;
      sodeck.flushed(e.id);
    }catch(error){
      if(flush!==e)return;
      frozen=false;sodeck.flushed(e.id,error.message);
    }finally{
      if(flush===e){flush=null;controls();if(!frozen)void sync.refresh();}
    }
  });
  lifecycle('transferCancelled',async()=>{
    if(flush?.freeze)sodeck.flushed(flush.id,t('runtime.request.cancelled.or.context.changed',{},'请求已取消或上下文已改变'));
    flush=null;frozen=false;controls();
    if(enabled){await sodeck.request('event',{action:'resumeInput'});await sync.refresh();}
  });
  lifecycle('unmount',stop);
  $('log-viewport').addEventListener('scroll',()=>{if(!active||restoring)return;schedule();});$('log-viewport').addEventListener('wheel',e=>{if(e.deltaY<0)void safe(protect);},{passive:true});$('log-viewport').addEventListener('pointerdown',()=>void safe(protect));$('log-viewport').addEventListener('keydown',e=>{if(['ArrowUp','PageUp','Home'].includes(e.key))void safe(protect);});
  $('log-query').addEventListener('compositionstart',()=>composing=true);$('log-query').addEventListener('compositionend',()=>{composing=false;void safe(query);});$('log-query').oninput=()=>{clearTimeout(queryTimer);queryTimer=setTimeout(()=>void safe(query),100);};for(const id of ['log-only','log-level','log-source'])$(id).onchange=()=>void safe(query);
  $('log-range').onchange=()=>{if(['custom','at'].includes($('log-range').value)){$('log-custom').hidden=$('log-range').value!=='custom';$('log-at-range').hidden=$('log-range').value!=='at';}else void safe(open);};$('log-read-custom').onclick=()=>void safe(open);$('log-read-at').onclick=()=>void safe(open);$('log-reload').onclick=()=>void safe(open);$('log-earlier').onclick=()=>void safe(async()=>{await protect();await client.intent('logs.earlier');await sync.refresh();});$('log-later').onclick=()=>void safe(async()=>{await protect();await client.intent('logs.later');await sync.refresh();});
  $('log-latest').onclick=()=>void safe(()=>submitRange('logs.latest'));$('log-previous').onclick=()=>void safe(async()=>{await client.command('logs.previous');await sync.refresh();});$('log-stop').onclick=()=>void safe(async()=>{await client.command('logs.stop');await sync.refresh();});$('log-search-history').onclick=()=>void safe(()=>search());$('log-resume-search').onclick=()=>void safe(()=>search(true));$('log-prev-match').onclick=()=>void safe(()=>navigate(-1));$('log-next-match').onclick=()=>void safe(()=>navigate(1));
  $('log-wrap').onchange=()=>{$('log-viewport').classList.toggle('no-wrap',!$('log-wrap').checked);renderer?.reflow();schedule();};$('log-show-source').onchange=schedule;$('log-detail-close').onclick=()=>{$('log-detail').hidden=true;$('log-viewport').focus();renderer?.reflow();schedule();};$('log-copy').onclick=()=>void safe(async()=>{const row=await client.detail(selected);if(await sodeckClipboard.writeText(row.raw,valid)===false)return;$('log-copy').textContent=t("ui.copied",{},"已复制");});$('log-export').onclick=()=>void safe(exportLogs);$('log-export-cancel').onclick=()=>cancelExport=true;
  addEventListener('keydown',e=>{if(!valid())return;if((e.ctrlKey||e.metaKey)&&e.key==='f'){e.preventDefault();$('log-query').focus();}if(e.key==='F3'){e.preventDefault();void safe(()=>navigate(e.shiftKey?-1:1));}if(e.key==='Escape'&&!$('log-detail').hidden){$('log-detail-close').click();}});
}
