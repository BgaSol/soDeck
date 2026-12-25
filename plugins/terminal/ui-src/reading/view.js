const t=(key,args={},fallback='')=>globalThis.pluginT?.(key,args,fallback)??fallback.replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
import {parseReading,checkpointFrames,createCheckpointReader} from './protocol.js';
import {createReadingModel} from './model.js';

const paths={up:'m5 9 3-3 3 3M8 6v7',down:'m5 7 3 3 3-3M8 10V3',bookmark:'M4 2h8v12l-4-3-4 3Z',folder:'M2 4h5l1.5 2H14v7H2Zm0 0V3h4l1 1',terminal:'m3 4 4 4-4 4m6 0h4',start:'M3 3h10M8 13V6m-3 3 3-3 3 3',check:'M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0Zm-9-0 2 2 4-4',error:'M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0ZM6 6l4 4m0-4-4 4',running:'M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0ZM7 5l4 3-4 3Z',input:'M4 8h8',unknown:'M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0ZM8 11h.01M6 6a2 2 0 1 1 3 1.7L8 9'};
const icon=name=>`<svg viewBox="0 0 16 16" aria-hidden="true"><path d="${paths[name]}"/></svg>`;
export function createReading(terminal,host,buffers,allowed){
  let disposed=false,paused=false,frame,kind,token='',mode='auto',stickyEnabled=true,fill=false,inputEnabled=false,notice='',selectedId,hoverRow,shell='',locationReason='';
  let locationValue,directoryKnown=false;const listeners=new Set();
  const layout=host.parentElement;
  const toolbar=document.createElement('div');toolbar.className='terminal-reading-toolbar';toolbar.setAttribute('aria-label',t("reading.toolbar", {}, "终端历史阅读"));
  const button=(label,name,action)=>{const b=document.createElement('button');b.type='button';b.className='reading-button';b.innerHTML=icon(name);const text=document.createElement('span');text.textContent=label;b.append(text);b.setAttribute('aria-label',label);b.title=label;b.onclick=action;return b;};
  const directory=document.createElement('div');directory.className='reading-directory';directory.innerHTML=icon('folder');
  const directoryText=document.createElement('span');directoryText.textContent=t("reading.current", {}, "当前终端");directory.append(directoryText);
  const readingContext=document.createElement('span');readingContext.className='reading-context';
  const locationGroup=document.createElement('div');locationGroup.className='reading-location';locationGroup.append(directory,readingContext);
  const information=document.createElement('details');information.className='reading-information';
  const integrationState=document.createElement('summary');integrationState.className='reading-integration';
  const informationText=document.createElement('p');informationText.className='reading-information-text';information.append(integrationState,informationText);
  const count=document.createElement('span');count.className='reading-position';
  const previous=button(t("reading.previous", {}, "上一处"),'up',()=>navigate(-1)),next=button(t("reading.next", {}, "下一处"),'down',()=>navigate(1));
  previous.querySelector('span').remove();next.querySelector('span').remove();
  const navigation=document.createElement('div');navigation.className='reading-navigation';navigation.setAttribute('role','group');navigation.setAttribute('aria-label',t("reading.position", {}, "阅读位置"));navigation.append(previous,count,next);
  const add=button(t("reading.add", {}, "添加标记"),'bookmark',()=>toggleManual(terminal.buffer.active.viewportY));
  add.classList.add('reading-add');
  const actions=document.createElement('div');actions.className='reading-actions';actions.append(information,navigation,add);toolbar.append(locationGroup,actions);layout.before(toolbar);
  const events=new AbortController(),{signal}=events;
  const closeInformation=event=>{if(!information.contains(event.target))information.open=false;};
  document.addEventListener('pointerdown',closeInformation,{capture:true,signal});document.addEventListener('focusin',closeInformation,{signal});
  information.addEventListener('keydown',event=>{if(event.key==='Escape'&&information.open){event.preventDefault();event.stopPropagation();information.open=false;integrationState.focus({preventScroll:true});}},{signal});
  const overlay=document.createElement('div');overlay.className='terminal-reading-overlay';host.append(overlay);
  const sticky=document.createElement('div');sticky.className='terminal-command-sticky';sticky.hidden=true;
  const title=document.createElement('span');title.className='reading-command-title';
  const stickyIcon=document.createElement('span');stickyIcon.className='reading-sticky-icon';stickyIcon.innerHTML=icon('terminal');
  const jump=button(t("reading.start", {}, "回到起点"),'start',()=>{const e=model.state().entries.find(e=>e.id===selectedId);if(e?.start&&!e.start.isDisposed)go(e.start.line);});sticky.append(stickyIcon,title,jump);host.append(sticky);
  for(const [node,key,property]of [[toolbar,'reading.toolbar','@aria-label'],[navigation,'reading.position','@aria-label'],[previous,'reading.previous','title'],[previous,'reading.previous','@aria-label'],[next,'reading.next','title'],[next,'reading.next','@aria-label'],[add,'reading.add','title'],[add,'reading.add','@aria-label'],[add.querySelector('span'),'reading.add','textContent'],[jump,'reading.start','@aria-label'],[jump.querySelector('span'),'reading.start','textContent']])globalThis.pluginBind?.(node,key,property);
  const live=document.createElement('span');live.className='reading-live';live.setAttribute('role','status');toolbar.append(live);
  const changed=()=>{schedule();for(const listener of listeners)listener();};
  const model=createReadingModel(terminal,buffers,changed);
  const readCheckpoint=createCheckpointReader(data=>{model.restore(data?.model);inputEnabled=data?.inputEnabled===true;});
  const normal=()=>terminal.buffer.active.type==='normal';
  const active=()=>!disposed&&!paused&&allowed()&&normal()&&mode!=='off';
  function result(e){return e.status==='running'?t("reading.running", {}, "执行中"):e.exitCode===undefined?t("reading.unconfirmed", {}, "结束未确认"):e.exitCode===0?t("reading.completed", {}, "已完成"):t('reading.exit',{code:e.exitCode}, "退出 {code}");}
  function status(e){return e.kind==='manual'?t("reading.marker", {}, "阅读标记"):e.kind==='input'?t("reading.input", {}, "输入位置"):(e.title||t("reading.command", {}, "已识别命令"))+' · '+result(e);}
  function go(row){terminal.scrollToLine(row);hoverRow=row;live.textContent=t('reading.line',{line:row+1}, "已定位到第 {line} 行");schedule();}
  function navigate(direction){const y=terminal.buffer.active.viewportY,positions=model.positions();const target=direction<0?positions.filter(p=>p.row<y).at(-1):positions.find(p=>p.row>y);if(target)go(target.row);}
  function toggleManual(row){if(!active())return;const existing=model.state().entries.find(e=>e.kind==='manual'&&!e.start.isDisposed&&e.start.line===row);if(existing)model.remove(existing.id);else model.add('manual',row);schedule();}
  function geometry(){const screen=host.querySelector('.xterm-screen');if(!screen)return;const rect=screen.getBoundingClientRect(),outer=host.getBoundingClientRect();return {x:rect.left-outer.left,y:rect.top-outer.top,height:rect.height,width:rect.width,ch:rect.height/terminal.rows};}
  function paint(){
    frame=undefined;if(disposed)return;
    toolbar.hidden=mode==='off';overlay.replaceChildren();sticky.hidden=true;readingContext.hidden=true;readingContext.textContent='';locationGroup.classList.remove('has-context');
    if(toolbar.hidden)information.open=false;
    const enabled=active(),g=geometry(),b=terminal.buffer.active,positions=model.positions();
    previous.disabled=!enabled||!positions.some(p=>p.row<b.viewportY);next.disabled=!enabled||!positions.some(p=>p.row>b.viewportY);add.disabled=!enabled;
    const index=positions.filter(p=>p.row<=b.viewportY).length;
    navigation.hidden=!positions.length;count.textContent=positions.length?`${index}/${positions.length}`:'';
    count.setAttribute('aria-label',t('reading.count',{index,count:positions.length}, "当前位置 {index}，共 {count} 处"));
    if(navigation.hidden&&navigation.contains(document.activeElement))add.focus({preventScroll:true});
    const explanation=notice||(!normal()?t("reading.takeoverHelp", {}, "应用接管中，返回普通终端后可继续标记"):mode==='manual'?t("reading.manualOnly", {}, "仅手动标记"):model.state().reason||(model.state().available?t("reading.connected", {}, "命令识别已连接"):t("reading.noCommands", {}, "未识别命令，可手动标记")));
    const executable=shell.split(/[\\/]/).at(-1)?.toLowerCase(),shellName=({bash:'Bash',zsh:'Zsh',pwsh:'PowerShell','powershell.exe':'PowerShell',powershell:'PowerShell'})[executable]||executable||t("reading.connected", {}, "命令识别已连接");
    integrationState.textContent=notice?t("reading.saveUnavailable", {}, "标记保存暂不可用"):!normal()?t("reading.takeover", {}, "应用接管中"):mode==='manual'?t("reading.manualOnly", {}, "仅手动标记"):model.state().available?shellName:inputEnabled?t("reading.enterEnabled", {}, "回车辅助已开启"):t("reading.manualAvailable", {}, "手动标记可用");
    integrationState.setAttribute('aria-label',t('reading.infoLabel',{status:integrationState.textContent}, "终端信息：{status}"));integrationState.title=t("reading.info", {}, "查看终端信息");information.classList.toggle('has-notice',!!notice);
    informationText.textContent=[directory.title||t("location.unknown", {}, "当前目录未确认"),shell&&`Shell：${shell}`, t("reading.encoding", {}, "编码：UTF-8"),locationReason,explanation].filter(Boolean).join('\n');
    if(!enabled||!g)return;
    const fragment=document.createDocumentFragment();
    for(const position of positions){
      if(position.row<b.viewportY||position.row>=b.viewportY+terminal.rows)continue;
      const e=position.entries.find(e=>e.kind==='manual')||position.entries.find(e=>e.kind==='command')||position.entries[0];
      const symbol=e.kind==='manual'?'bookmark':e.kind==='input'?'input':e.status==='running'?'running':e.exitCode===undefined?'unknown':e.exitCode===0?'check':'error';
      const marker=button(status(e),symbol,()=>go(position.row));marker.classList.add('reading-marker');marker.classList.toggle('is-error',e.exitCode>0);marker.classList.toggle('is-input',e.kind==='input');marker.querySelector('span').remove();
      marker.style.left=Math.max(0,g.x-30)+'px';marker.style.top=(g.y+(position.row-b.viewportY)*g.ch)+'px';marker.style.height=g.ch+'px';
      marker.oncontextmenu=event=>{if(e.kind!=='command'){event.preventDefault();model.remove(e.id);}};fragment.append(marker);
      if(e.kind==='command'){
        const line=document.createElement('div');line.className='reading-separator'+(fill?' has-fill':'');line.style.cssText=`left:${g.x}px;top:${g.y+(position.row-b.viewportY)*g.ch}px;width:${g.width}px;height:${g.ch}px`;fragment.append(line);
        // Only use empty cells at the right edge; shell text and wrapped commands always win.
        const row=b.getLine(position.row),reserved=Math.ceil(100/(g.width/terminal.cols))+1;
        if(terminal.cols>reserved+20&&row&&!row.translateToString(true,terminal.cols-reserved).trim()){
          const meta=document.createElement('span');meta.className='reading-result'+(e.exitCode>0?' is-error':'');meta.textContent=result(e);meta.style.cssText=`left:${g.x+g.width-100}px;top:${g.y+(position.row-b.viewportY)*g.ch}px;height:${g.ch}px`;fragment.append(meta);
        }
      }
    }
    const range=model.state().entries.find(e=>e.kind==='command'&&e.range&&e.output&&!e.output.isDisposed&&e.output.line<=b.viewportY&&((e.end&&!e.end.isDisposed&&e.end.line>b.viewportY)||e.status==='running'));
    selectedId=range?.id;
    const context=range||model.state().entries.find(e=>e.kind==='command'&&e.start&&!e.start.isDisposed&&e.start.line===b.viewportY);
    if(context?.title){readingContext.textContent=t('reading.context',{title:context.title.replace(/\s+/g,' ')}, "正在阅读 {title}");readingContext.title=context.title;readingContext.hidden=false;}else readingContext.removeAttribute('title');
    if(stickyEnabled&&range?.title&&(!range.start||range.start.isDisposed||range.start.line<b.viewportY)&&!host.querySelector('.terminal-search:not([hidden])')){
      sticky.hidden=false;title.textContent=range.title.replace(/\s+/g,' ');title.title=range.title;
      jump.disabled=!range.start||range.start.isDisposed;jump.title=jump.disabled?t("reading.startExpired", {}, "起点已不在历史中"):t("reading.start", {}, "回到起点");
      readingContext.hidden=true;
    }
    locationGroup.classList.toggle('has-context',!readingContext.hidden);
    const focusRow=hoverRow??b.viewportY;
    const guide=model.state().entries.find(e=>e.kind==='command'&&e.range&&e.output&&!e.output.isDisposed&&(e.start&&!e.start.isDisposed?e.start.line:e.output.line)<=focusRow&&((e.end&&!e.end.isDisposed&&e.end.line>focusRow)||e.status==='running'));
    if(guide&&hoverRow!==undefined){const start=Math.max(b.viewportY,guide.output.line),end=Math.min(b.viewportY+terminal.rows,guide.end&&!guide.end.isDisposed?guide.end.line:b.length),line=document.createElement('div');line.className='reading-range';line.style.cssText=`left:${Math.max(0,g.x-19)}px;top:${g.y+(start-b.viewportY)*g.ch}px;height:${Math.max(0,end-start)*g.ch}px`;fragment.append(line);}
    overlay.append(fragment);
  }
  function schedule(){if(!disposed&&!paused&&!frame)frame=requestAnimationFrame(paint);}
  const osc=terminal.parser.registerOscHandler(633,text=>{
    if(kind==='snapshot')return readCheckpoint(text);
    if(kind!=='data')return false;
    const event=parseReading(text,token);if(!event)return false;
    if(mode==='auto')model.event(event);return true;
  });
  const scroll=terminal.onScroll(schedule),render=terminal.onRender(schedule),resize=terminal.onResize(schedule),buffer=terminal.buffer.onBufferChange(()=>{if(!normal())model.interrupt(t("reading.takeover", {}, "应用接管中"));schedule();});
  const observe=new ResizeObserver(schedule);observe.observe(host);
  const move=event=>{const g=geometry();if(g){hoverRow=terminal.buffer.active.viewportY+Math.floor((event.clientY-host.getBoundingClientRect().top-g.y)/g.ch);schedule();}};
  const leave=()=>{hoverRow=undefined;schedule();};host.addEventListener('pointermove',move);host.addEventListener('pointerleave',leave);
  function updateLocation(value){locationValue=value;locationReason=value.reason||({'unsupported-shell':t("location.unsupportedShell", {}, "此 Shell 不支持自动目录识别"),'hook-conflict':t("location.hookConflict", {}, "已有 Shell 调试钩子，自动目录识别不可用"),'handshake-timeout':t("location.timeout", {}, "未收到目录启动报告"),'manual-setup':t("location.manualSetup", {}, "目录兼容模式需要 OSC 7 配置及正确主机名"),'disabled':t("location.disabled", {}, "目录识别已关闭"),'invalid-report':t("location.invalid", {}, "目录报告无效")}[value.reasonCode])||'';if(value.state==='known'){directoryKnown=true;directoryText.textContent=value.path;directory.title=value.path;}else if(value.activity==='busy'&&directoryKnown){directory.title=t('location.recent',{path:directoryText.textContent}, "最近确认目录：{path}");}else{directoryKnown=false;directoryText.textContent=t("reading.current", {}, "当前终端");directory.title=t("location.unknown", {}, "当前目录未确认");}schedule();}
  addEventListener('sodeck:localeChanged',()=>{if(locationValue)updateLocation(locationValue);else directoryText.textContent=t('reading.current', {}, "当前终端");schedule();},{signal});
  return {
    model,
    mount(mount){token=mount.data.integration?.token||'';shell=mount.data.integration?.shell||'';if(!directoryKnown)directoryText.textContent=t('reading.current',{},'当前终端');this.settings(mount.settings);},
    settings(value){const v=value?.values||{},before=mode;mode=['manual','off'].includes(v.readingMode)?v.readingMode:'auto';host.classList.toggle('has-reading-gutter',mode!=='off');stickyEnabled=v.commandSticky!==false;fill=v.commandFill===true;if(mode!==before)model.suspend(mode!=='auto');schedule();},
    location:updateLocation,
    frame(type){kind=type;if(type==='reset'){model.reset();notice='';}},
    checkpoint(){return checkpointFrames({version:1,inputEnabled,model:model.snapshot()});},
    revision(){return model.revision()+':'+inputEnabled;},
    submit(){if(!active()||mode!=='auto'||!inputEnabled||model.state().available)return;return buffers.marker(terminal.buffer.active.baseY+terminal.buffer.active.cursorY);},
    submitted(marker,success){if(!marker)return;if(success&&!marker.isDisposed&&normal())model.add('input',marker.line);marker.dispose();},
    contextActions(row){if(!active())return [];const target=Number.isInteger(row)?row:terminal.getSelectionPosition()?.start.y??terminal.buffer.active.viewportY;const input=model.state().entries.find(e=>e.kind==='input'&&!e.start.isDisposed&&e.start.line===target);return [{get label(){return t('reading.toggleMarker');},action:()=>toggleManual(target)},...(input?[{get label(){return t('reading.removeInput');},action:()=>model.remove(input.id)}]:[]),...(mode==='auto'?[{get label(){return t('reading.enterMarkers');},checked:inputEnabled,get title(){return t('reading.enterHelp');},action:()=>{inputEnabled=!inputEnabled;changed();}}]:[]),...(model.state().entries.some(e=>e.kind==='input')?[{get label(){return t('reading.clearInputs');},action:()=>model.clearInputs()}]:[])];},
    pause(){paused=true;cancelAnimationFrame(frame);frame=undefined;sticky.hidden=true;information.open=false;overlay.replaceChildren();},
    resume(){paused=false;schedule();},
    update:schedule,
    storageError(message=''){notice=message?t("reading.saveFailed", {}, "阅读标记保存暂不可用：")+message:'';schedule();},
    interrupt(){model.interrupt();schedule();},
    positions:()=>mode==='off'?[]:model.positions(),
    onChanged(listener){listeners.add(listener);return {dispose(){listeners.delete(listener);}};},
    navigateRow:go,
    dispose(){disposed=true;events.abort();cancelAnimationFrame(frame);listeners.clear();observe.disconnect();osc.dispose();scroll.dispose();render.dispose();resize.dispose();buffer.dispose();model.dispose();toolbar.remove();overlay.remove();sticky.remove();host.classList.remove('has-reading-gutter');host.removeEventListener('pointermove',move);host.removeEventListener('pointerleave',leave);}
  };
}
