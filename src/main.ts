import {invoke} from '@tauri-apps/api/core';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {Shell} from './shell';
import {Workspaces} from './workspaces';
import {ServerManager} from './servers';
import {ConnectionsUi} from './connections';
import {ServerPicker} from './server-picker';
import {startConsole} from './console';
import './style.css';
import './text-menu.js';
import {observePluginIcons} from './ui';
import {startLocalization,t} from './localization.ts';
observePluginIcons();
const win=getCurrentWindow();
let stopLocalization: (()=>void)|undefined;
while(!stopLocalization){
  try{stopLocalization=await startLocalization();}
  catch{
    const root=document.querySelector('#app')!;root.replaceChildren();
    const message=document.createElement('p');message.textContent=t('startup.localeFailed',{},'Unable to read language settings. Please retry.');
    const retry=document.createElement('button');retry.textContent=t('startup.retry',{},'Retry');root.append(message,retry);
    await new Promise<void>(resolve=>retry.addEventListener('click',()=>resolve(),{once:true}));
  }
}
window.addEventListener('pagehide',()=>stopLocalization?.(),{once:true});
document.body.classList.toggle('secondary-window',win.label!=='main');
await invoke('close_register_host');
const notify=(message:string)=>{const node=document.createElement('div');node.className='toast toast-error';node.textContent=message;document.querySelector('#toasts')?.append(node);setTimeout(()=>node.remove(),5000);};
const textMenu=window.installTextMenu({read:async(valid,source)=>{const text=await invoke<string>('clipboard_text',{operation:'read',purpose:source?.matches('[data-server-share-code]')?'serverShare':null});return valid()?text:null;},write:async(text,valid,source)=>{if(!valid())return false;await invoke('clipboard_text',{operation:'write',text,purpose:source?.matches('[data-server-share-code]')?'serverShare':null});return valid();},notify});
const shell=new Shell(document.querySelector('#app')!,win.label==='main');
const servers=win.label==='main'?new ServerManager(shell.catalog,notify):undefined;
if(servers)servers.onSelection=()=>shell.selectionChanged();
const workspaces=new Workspaces(shell.tabs,shell.content,notify);
const connections=new ConnectionsUi(win.label,views=>{servers?.setConnections(views);picker?.setConnections(views);shell.connectionsChanged(views);},notify);
if(servers)servers.connectionActions=connections;
const picker=win.label!=='main'?new ServerPicker(shell.pickerButton,id=>connections.connect(id),notify,win.label):undefined;
shell.attach(workspaces,connections);
window.addEventListener('pagehide',()=>{textMenu.dispose();connections.dispose();},{once:true});
await startConsole(shell,workspaces,servers,connections,picker,win).catch(error=>notify(String(error)));
