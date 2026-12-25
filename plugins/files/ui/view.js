const t=(key,args={},fallback='')=>globalThis.pluginT?.(key,args,fallback)??fallback.replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
import {SharedState} from './sdk/state.js';
import {connectDirectoryFollow} from './directory-follow.js';
import {connectMounts} from './mounts.js';
import {openRemoteFile} from './file-editor/open.js';

const root=document.querySelector('#root');
const request=(method,params)=>sodeck.request(method,params);
let release;
addEventListener('sodeck:mount',async ({detail:mount})=>{
  release?.();
  const events=new AbortController();
  release=()=>events.abort();
  for(const type of ['sodeck:contextChanged','sodeck:unmount','unload']){
    addEventListener(type,release,{signal:events.signal});
  }
  if(mount.viewType==='files'){
    mountBrowser(mount,events.signal);
    return;
  }
  const css=document.createElement('link');
  css.rel='stylesheet';
  css.href=new URL('./file-editor/editor.css',import.meta.url).href;
  document.head.append(css);
  events.signal.addEventListener('abort',()=>css.remove());
  const {mountRemoteFileEditor}=await import('./file-editor/index.js');
  if(events.signal.aborted)return;
  const editor=mountRemoteFileEditor({root,mount,configureDownloads:({path,...bindings})=>
    new FileTransfers({...bindings,mount,target:()=>path.slice(0,path.lastIndexOf('/'))||'/'})});
  events.signal.addEventListener('abort',editor.dispose);
});

function mountBrowser(mount,signal){
  const listen=(name,fn)=>addEventListener('sodeck:'+name,fn,{signal});
  const id=mount.data.fileId;
  const data=(action,args={})=>{
    if(signal.aborted)return Promise.reject(Object.assign(new Error(t('navigation.cancelled',{},'定位已取消')),{code:'cancelled'}));
    return request('data',{op:'files',id,action,...args});
  };
  const event=args=>{
    if(!activated||signal.aborted||(frozen&&args.action!=='selection.release'))return Promise.reject(new Error(t('page.transferring',{},'界面正在交接')));
    return request('event',args);
  };
  let activated=false,frozen=false,visible=mount.visible!==false,connected=mount.connected!==false;
  let following,mounts,settingsSnapshot=mount.settings,flushing;
  let persistTimer,pendingNavigation=false,persistJob;

  const title=()=>{document.title=t('plugin.name',{},'文件');};
  const theme=tokens=>{for(const [name,value]of Object.entries(tokens||{}))document.documentElement.style.setProperty('--'+name,value);};
  title();
  theme(mount.tokens);
  root.inert=true;
  root.className='browser-root';
  const host=document.createElement('section'),footer=document.createElement('footer'),status=document.createElement('div');
  footer.className='sd-edge-top';
  status.className='status';
  status.setAttribute('role','status');
  footer.append(status);
  root.replaceChildren(host,footer);
  function message(text,error=false,report=true){
    if(signal.aborted)return;
    SoDeckMotion.setMotionText(status,text);
    status.classList.toggle('error',error);
    if(error&&report)void event({action:'error',message:String(text).slice(0,2048)}).catch(()=>{});
  }
  const transfers=new FileTransfers({mount,fileId:id,data,event,request,message,host:root,
    target:()=>tree.targetDirectory(),ambiguous:()=>tree.ambiguousTarget(),refresh:(paths,current)=>tree.refreshChanged(paths,current)});
  const tree=new FileTree(host,{data,event,request,openFile:path=>openRemoteFile({path,mount,fileId:id}),
    download:path=>transfers.download([path]),message,state:mount.data.navigation,transfers});
  tree.preferences(settingsSnapshot?.values||{showHidden:true,density:'compact',fontSize:12});
  async function applySettings(snapshot){
    if(!snapshot||signal.aborted)return;
    if(settingsSnapshot&&settingsSnapshot.definitionToken===snapshot.definitionToken&&BigInt(settingsSnapshot.revision)>BigInt(snapshot.revision))return;
    settingsSnapshot=snapshot;
    tree.preferences(snapshot.values);
    following?.settings(snapshot);
    if(snapshot.revision)await request('settings',{op:'applied',pageId:snapshot.pageId,definitionToken:snapshot.definitionToken,revision:snapshot.revision}).catch(()=>{});
  }
  async function saveFollow(followTerminal){
    const snapshot=await request('settings',{op:'get'});
    if(signal.aborted||frozen)return;
    const result=await request('settings',{op:'save',requestId:crypto.randomUUID(),definitionToken:snapshot.definitionToken,
      baseRevision:snapshot.revision,values:{...snapshot.values,followTerminal}});
    await applySettings(result.snapshot);
  }
  function scheduleNavigation(){
    if(!activated||signal.aborted)return;
    pendingNavigation=true;
    clearTimeout(persistTimer);
    if(!frozen)persistTimer=setTimeout(()=>void saveNavigation().catch(error=>message(error.message,true)),100);
  }
  async function saveNavigation(){
    clearTimeout(persistTimer);
    if(persistJob)return persistJob;
    persistJob=(async()=>{
      while(pendingNavigation&&!signal.aborted){
        pendingNavigation=false;
        const state=tree.snapshot();
        if(following)state.follow=following.snapshot();
        await request('event',{action:'navigation',state});
      }
    })();
    try{await persistJob;}catch(error){pendingNavigation=true;throw error;}
    finally{persistJob=null;}
  }

  // A Surface owns one pair of controllers. Only the directory collaboration
  // keeps receiving publications while hidden. A new Context gets a new iframe.
  function sync(){
    root.inert=!activated||frozen;
    if(frozen||!visible||!connected)tree.suspendInteractions();
    transfers.freeze(frozen);
    if(!activated)return;
    if(!frozen){
      void transfers.activate();
      if(!mounts)mounts=connectMounts(tree,{...mount,visible,connected},{client:new SharedState(mount),data});
      if(connected&&!following)following=connectDirectoryFollow(tree,{...mount,visible,settings:settingsSnapshot},
        {client:new SharedState(mount),data,changed:scheduleNavigation,save:saveFollow});
    }
    mounts?.lifecycle({visible,connected,frozen});
    following?.lifecycle({active:connected,visible,frozen});
  }
  function recover(){
    frozen=false;
    sync();
    if(pendingNavigation)scheduleNavigation();
  }
  listen('surfaceReady',()=>{
    if(activated)return;
    activated=true;
    sync();
    scheduleNavigation();
  });
  listen('visibilityChanged',e=>{
    visible=e.detail.visible;
    transfers.visibility(visible);
    sync();
  });
  listen('connectionChanged',e=>{
    connected=e.detail.connected;
    transfers.connection(connected,e.detail.connectionEnded);
    sync();
  });
  listen('flush',async ({detail})=>{
    flushing=detail;
    const current=()=>!signal.aborted&&flushing===detail;
    try{
      if(detail.freeze){
        frozen=true;
        clearTimeout(persistTimer);
        tree.cancelNavigation();
        sync();
        await following?.flush();
        if(!current())return;
      }
      await tree.flush();
      if(!current())return;
      // Navigation is an accepted write. Finish it before returning the handoff.
      if(activated)await saveNavigation();
      if(!current())return;
      if(!detail.freeze)recover();
      sodeck.flushed(detail.id);
    }catch(error){
      if(!current())return;
      recover();
      sodeck.flushed(detail.id,error.message);
    }finally{
      if(current())flushing=undefined;
    }
  });
  listen('transferCancelled',()=>{
    if(flushing?.freeze){
      sodeck.flushed(flushing.id,t('page.transferCancelled',{},'界面交接已取消'));
      flushing=undefined;
    }
    recover();
  });
  listen('localeChanged',title);
  listen('themeChanged',e=>theme(e.detail.tokens));
  listen('settingsChanged',e=>void applySettings(e.detail.settings));
  listen('textMenuError',e=>message(e.detail,true));
  listen('focus',()=>tree.focus());
  listen('localFileDrop',e=>{if(activated&&!frozen&&visible&&connected)tree.nativeDrop(e.detail);});
  signal.addEventListener('abort',()=>{
    clearTimeout(persistTimer);
    following?.dispose();
    mounts?.dispose();
    transfers.dispose();
    tree.dispose();
  });
  void tree.start().then(()=>{
    if(signal.aborted)return;
    tree.onNavigationChanged=scheduleNavigation;
    void applySettings(settingsSnapshot);
    sodeck.prepared(true,true);
  }).catch(error=>message(error.message,true));
}
