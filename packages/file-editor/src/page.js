import {t} from './localization.js';
import {updateMonacoLanguage} from './monaco-nls.js';
/* Standard remote file editor. The core owns IO and document facts. */
import './style.css';
import {setMotionText} from '../../../src/motion.js';
import {loadFont} from '../../../src/font-loader.js';
import {fontPresets,fontAsset} from '../../../plugins/shared/font-presets.js';
import {readDocument} from './read-document.js';
import {createDraftSync} from './draft-sync.js';
let mounted=false;
export function mountRemoteFileEditor({root,mount,configureDownloads}) {
 if(mounted)throw new Error(t('page.single'));
 mounted=true;
 const listeners=[];
 const addEventListener=(type,fn)=>{window.addEventListener(type,fn);listeners.push([type,fn]);};
 let id,codeEditor,status,transfers,cancelButton,eol='\n',bom=false,loaded=false,positionTimer,draft,saveRequest,exportRequest,saveSequence=0n,exportSequence=0n,flushTicket=0;
 const jobWatches=new Map();
 const request=(method,params)=>sodeck.request(method,params);
 let connectionEnded=false;
 let activated=false,readOnly=false,transferFrozen=false,composing=false,mountData;
 let settingsSnapshot,settingsEpoch=0,disposed=false,statusMessage;
 async function applySettings(snapshot,force=false){
  if(!snapshot||disposed)return;
  if(settingsSnapshot&&settingsSnapshot.definitionToken===snapshot.definitionToken&&BigInt(settingsSnapshot.revision)>BigInt(snapshot.revision))return;
  if(!force&&settingsSnapshot?.definitionToken===snapshot.definitionToken&&settingsSnapshot.revision===snapshot.revision)return;
  settingsSnapshot=snapshot;const ticket=++settingsEpoch,v=snapshot.values;
  // Cache preferences while the first document snapshot is still being read.
  if(!loaded)return;
  let error;
  if(codeEditor){
   let family;
   try{family=await loadFont(v.font,fontPresets,fontAsset);}catch(e){error=e.message;try{family=await loadFont({source:'preset',id:'jetbrains-mono'},fontPresets,fontAsset);}catch{family='monospace';}}
   if(disposed||ticket!==settingsEpoch)return;
   codeEditor.preferencesChanged(v,family);
  }
  if(disposed||ticket!==settingsEpoch)return;
  if(snapshot.revision)await request('settings',{op:'applied',pageId:snapshot.pageId,definitionToken:snapshot.definitionToken,revision:snapshot.revision,...(error?{error}:{})}).catch(()=>{});
 }
 const data=(action,args={})=>request('data',{...args,op:'files',id,action});
 const event=args=>disposed||!activated||readOnly||transferFrozen||connectionEnded?(args.action==='navigation'?Promise.resolve({}):Promise.reject(new Error(t('page.transfer')))):request('event',args);
 function message(text,error=false,report=true){statusMessage=undefined;if(status){setMotionText(status,text);status.classList.toggle('error',error);}if(error&&report)void event({action:'error',message:String(text).slice(0,2048)}).catch(()=>{});}
 function showState(key,args={}){message(t(key,args));statusMessage={key,args};}
 function perform(fn){return Promise.resolve().then(fn).catch(e=>message(e.message,true));}
 const size=n=>n==null?'':Number(n)<1024?`${n} B`:`${(Number(n)/1024).toFixed(1)} KiB`;
 function button(key,fn,cls=''){const b=document.createElement('button');b.dataset.editorAction=key;b.textContent=t(key);b.className='sd-control '+cls;b.addEventListener('click',()=>void perform(fn));return b;}
 async function project(){if(loaded&&!connectionEnded)await event({action:'editorState',editRevision:draft.state().revision});}
 async function watchJob(kind,operation,startError){
  if(disposed||jobWatches.get(kind)?.requestId===operation.requestId)return;
  clearTimeout(jobWatches.get(kind)?.timer);
  const watch={requestId:operation.requestId};jobWatches.set(kind,watch);if(cancelButton)cancelButton.hidden=false;
  const current=()=>!disposed&&jobWatches.get(kind)===watch;
  const poll=async()=>{
   if(!current())return;
   try{
    let state;
    if(kind==='save'&&startError&&!watch.state){
     // An event can fail before save.start or lose its reply after acceptance.
     // Only fence a still-unused sequence. Never cancel a known running job.
     const latest=await data('save.status');
     if(!current())return;
     if(latest.state==='idle'&&BigInt(latest.draft.saveSequence)<BigInt(operation.sequence)){
      state=await data('save.reconcile',operation);
     }else if(latest.request?.requestId===operation.requestId)state=latest;
    }
    state??=await data(kind+'.status',{requestId:operation.requestId});
    if(!current())return;
    const busy=['running','committing','waitingInput','writing'].includes(state.state);
    const revision=draft.state().revision;
    const changed=watch.state!==state.state;
    if(changed||watch.revision!==revision){
     // The receipt stays authoritative even when its tab update fails.
     try{await project();watch.revision=revision;}catch{watch.revision=undefined;}
     if(!current())return;
    }
    if(busy&&(changed||watch.lastError!==undefined))showState(kind==='export'?'export.pending':state.state==='committing'?'save.confirming':'save.pending');
    watch.state=state.state;
    watch.lastError=undefined;
    if(busy){watch.timer=setTimeout(poll,300);return;}
    jobWatches.delete(kind);if(cancelButton)cancelButton.hidden=jobWatches.size===0;
    if(['notCommitted','unknown','failed'].includes(state.state)){
     const rejected=startError&&state.state==='notCommitted'&&!state.id;
     message(rejected?String(startError.message||startError):state.error||t('operation.incomplete'),true);return;
    }
    if(kind==='save')message(state.result?.warning||(state.result?.draftRef?.revision===draft.state().reference.revision&&draft.state().revision===draft.state().committedRevision?t('save.done'):t('save.previous')));
    else message(state.state==='cancelled'?t('export.cancelled'):t('export.done',{path:state.path}));
   }catch(e){
    if(!current())return;
    const reason=String(e?.message||e);
    if(watch.lastError!==reason){watch.lastError=reason;message(t('operation.unknown',{reason}),true);}
    watch.timer=setTimeout(poll,1000);
   }
  };await poll();
 }
 async function previous(kind,operation){
  if(!operation)return;
  const state=await data(kind+'.status',{requestId:operation.requestId});
  if(['running','committing','waitingInput','writing'].includes(state.state)){await watchJob(kind,operation);throw new Error(t('operation.pending'));}
  if(state.state==='unknown')throw new Error(state.error||t('save.unknown'));
  await data(kind+'.release',{requestId:operation.requestId});
 }
 async function startJob(kind,ref){
  if(disposed||!activated||readOnly||transferFrozen)throw new Error(t('page.transfer'));
  const operation={requestId:crypto.randomUUID(),expectedDraftRef:ref};
  let startError;
  try{
   if(kind==='save'){
    saveRequest=Object.assign(operation,{sequence:String(++saveSequence),expectedContext:mountData.context});
    await event({action:'save',...operation});
   }else{
    exportRequest=Object.assign(operation,{sequence:String(++exportSequence)});
    await data('export.start',{path:mountData.data.path,...operation});
   }
  }catch(cause){startError=cause;}
  void watchJob(kind,operation,startError);
 }
 async function exportDraft(){
  if(!loaded||codeEditor?.composing)throw new Error(t('input.finish'));
  await previous('export',exportRequest);exportRequest=undefined;
  await draft.action(ref=>startJob('export',ref));
 }
 async function download(target){await transfers.download([target]);}
 function encoded(){return codeEditor.bytes();}
 async function flushPosition(){clearTimeout(positionTimer);if(codeEditor&&activated&&!connectionEnded&&!readOnly&&!transferFrozen)await event({action:'position',cursor:codeEditor.selection().active,scroll:Math.round(codeEditor.editor.getScrollTop()),editorState:codeEditor.state()});}
 function position(){clearTimeout(positionTimer);if(activated&&!transferFrozen)positionTimer=setTimeout(()=>void flushPosition().catch(()=>{}),150);}
 function stage(){draft?.change();}
 async function save(){
  if(!loaded)throw new Error(t('file.notReady'));
  if(codeEditor?.composing)throw new Error(t('input.composing'));
  await previous('save',saveRequest);saveRequest=undefined;
  await draft.action(ref=>startJob('save',ref));
 }
 function theme(tokens){for(const [name,value]of Object.entries(tokens||{}))document.documentElement.style.setProperty('--'+name,value);codeEditor?.theme(tokens||{});}
 async function init(m){
  loaded=false;activated=false;readOnly=Boolean(m.readOnly);connectionEnded=Boolean(m.connectionEnded||m.data.connectionEnded);mountData=m;root.inert=readOnly;
  settingsSnapshot=m.settings;
  id=m.data.fileId;theme(m.tokens);root.replaceChildren();
  status=document.createElement('div');status.className='status';status.setAttribute('role','status');
  const footer=document.createElement('footer');footer.className='sd-edge-top';footer.append(status);

  {
   root.className='editor-root';const header=document.createElement('header');header.className='editor-toolbar';root.append(header);
   const title=document.createElement('span');title.className='path';title.textContent=m.data.path;title.title=m.data.path;header.append(title,button('action.save',save,'sd-primary'),button('action.search',()=>codeEditor?.openSearch()));
   if(configureDownloads)header.append(button('action.download',()=>download(m.data.path)));
   header.append(button('action.export',exportDraft));
   transfers=configureDownloads?.({fileId:id,data,event,request,message,host:root,path:m.data.path});
   cancelButton=button('action.cancel',async()=>{
    for(const [kind,operation]of [['save',saveRequest],['export',exportRequest]])if(operation)await data(kind+'.cancel',operation);
   });cancelButton.hidden=true;header.append(cancelButton);
   const exportHint=document.createElement('p');exportHint.className='editor-export-hint';exportHint.dataset.editorHint='true';exportHint.textContent=(configureDownloads?t('download.hint'):'')+t('export.hint');root.append(exportHint);
   const editorHost=document.createElement('section');editorHost.className='code-editor';editorHost.dataset.ready='false';editorHost.setAttribute('aria-label',t('editor.label'));root.append(editorHost,footer);showState('file.reading');
   const {info,bytes}=await readDocument(data,m.data.path);
   let text;try{text=new TextDecoder('utf-8',{fatal:true,ignoreBOM:true}).decode(bytes);}catch{throw new Error(t('file.utf8'));}
   if(text.includes('\0'))throw new Error(t('file.binary'));
   bom=text.startsWith('\uFEFF');if(bom)text=text.slice(1);
   const crlf=(text.match(/\r\n/g)||[]).length,lf=(text.match(/\n/g)||[]).length;
   if(text.replaceAll('\r\n','').includes('\r')||(crlf>0&&crlf!==lf))throw new Error(t('file.lineEndings'));
   eol=crlf?'\r\n':'\n';
   const {FileEditor}=await import('./editor.js');if(disposed)return;
   saveSequence=BigInt(info.saveSequence||0);exportSequence=BigInt(info.exportSequence||0);
   draft=createDraftSync({data,read:encoded,info,editRevision:m.data.editRevision||0,changed:()=>{void project().catch(e=>message(e.message,true));},error:e=>message(e.message,true)});
   codeEditor=new FileEditor({host:editorHost,footer,path:m.data.path,text:text.replaceAll('\r\n','\n'),bom,eol,state:m.data.editorState,cursor:m.data.cursor,scroll:m.data.scroll,notify:message,change:stage,position,save:()=>void perform(save)});codeEditor.theme(m.tokens||{});loaded=true;
   await applySettings(settingsSnapshot||{pageId:'editor',values:{font:{source:'preset',id:'jetbrains-mono'},fontSize:14,lineHeight:1.5,wordWrap:false,tabSize:4}},true);
   codeEditor.readOnly(connectionEnded||readOnly||!activated);editorHost.dataset.ready='true';
   message('UTF-8'+(bom?' BOM':'')+(eol==='\r\n'?' · CRLF':' · LF')+' · '+size(info.size));
  }
  sodeck.prepared(true,false);
 }
 void perform(()=>init(mount));
 addEventListener('sodeck:localeChanged',()=>{
  updateMonacoLanguage();
  for(const node of root.querySelectorAll('[data-editor-action]'))node.textContent=t(node.dataset.editorAction);
  const hint=root.querySelector('[data-editor-hint]');if(hint)hint.textContent=(configureDownloads?t('download.hint'):'')+t('export.hint');
  const host=root.querySelector('.code-editor');host?.setAttribute('aria-label',t('editor.label'));
  if(statusMessage)showState(statusMessage.key,statusMessage.args);
  codeEditor?.languageChanged();
 });
 addEventListener('sodeck:themeChanged',e=>theme(e.detail.tokens));
 addEventListener('sodeck:settingsChanged',e=>void applySettings(e.detail.settings,true));
 addEventListener('sodeck:textMenuError',e=>message(e.detail,true));
 addEventListener('sodeck:focus',()=>codeEditor?.focus());
 addEventListener('sodeck:visibilityChanged',e=>{transfers?.visibility(e.detail.visible);codeEditor?.visibility(e.detail.visible);});
 addEventListener('sodeck:connectionChanged',e=>{transfers?.connection?.(e.detail.connected,e.detail.connectionEnded);if(e.detail.connectionEnded){connectionEnded=true;codeEditor?.readOnly(true);for(const b of root.querySelectorAll('[data-editor-action="action.save"],[data-editor-action="action.download"]'))b.disabled=true;message(t('connection.changed'));}});
 addEventListener('sodeck:contextChanged',e=>{
  mountData.context=e.detail.context;
  if(transfers?.connection)transfers.connection(false,true);
  else transfers?.invalidate?.();
  message(t('connection.changed'));
 });
 addEventListener('sodeck:flush',async e=>{
  const ticket=++flushTicket;
  try{
   if(composing||codeEditor?.composing)throw new Error(t('input.composing'));
   if(e.detail.freeze===true){root.inert=true;codeEditor?.readOnly(true);transfers?.freeze?.(true);}
   await draft?.flush();await project();await flushPosition();
   if(disposed||ticket!==flushTicket)return;
   transferFrozen=e.detail.freeze===true;root.inert=readOnly||transferFrozen;codeEditor?.readOnly(connectionEnded||readOnly||transferFrozen);
   sodeck.flushed(e.detail.id);
  }catch(error){
   if(disposed||ticket!==flushTicket)return;
   transferFrozen=false;root.inert=readOnly;transfers?.freeze?.(false);codeEditor?.readOnly(connectionEnded||readOnly);
   sodeck.flushed(e.detail.id,error.message);
  }
 });
 addEventListener('sodeck:surfaceReady',()=>{
  activated=true;readOnly=false;transferFrozen=false;root.inert=false;codeEditor?.readOnly(connectionEnded);
  void transfers?.activate?.();
  if(connectionEnded){for(const b of root.querySelectorAll('[data-editor-action="action.save"],[data-editor-action="action.download"]'))b.disabled=true;message(t('connection.changed'));}
  if(draft)void data('save.status').then(job=>{if(disposed||saveRequest)return;saveRequest=job.request||undefined;saveSequence=BigInt(job.draft?.saveSequence||saveSequence);if(saveRequest)return watchJob('save',saveRequest);}).catch(error=>message(error.message,true));
 });
 addEventListener('sodeck:transferCancelled',()=>{flushTicket++;transferFrozen=false;root.inert=readOnly;transfers?.freeze?.(false);codeEditor?.readOnly(connectionEnded||readOnly);});
 function dispose(){if(disposed)return;disposed=true;flushTicket++;settingsEpoch++;draft?.dispose();for(const watch of jobWatches.values())clearTimeout(watch.timer);jobWatches.clear();clearTimeout(positionTimer);codeEditor?.dispose();transfers?.dispose();for(const [type,fn]of listeners)window.removeEventListener(type,fn);mounted=false;}
 addEventListener('sodeck:unmount',dispose);
 addEventListener('unload',dispose);
 return {dispose};
}
