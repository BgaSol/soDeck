import {escape as e} from './ui';
import {locale,t,subscribeLocale} from './localization';
import {sameContext} from './connection-presentation';
import type {Context} from './workspaces';
import type {ConnectionView} from './connections';

type Call=<T>(command:string,args?:Record<string,unknown>)=>Promise<T>;
interface Node {name:string;protocol:string;endpoint:string;username:string|null}
interface DisconnectionDetails {
  eventId:string; context:Context; detectedAt:number; summary:string; explanation:string; hint:string;
  target:Node; detectedNode?:Node|null; route:Node[]; omittedNodes:number; reason:{code:string;nodeIndex:number|null;systemCode:number|null;sshCode:number|null;detail:string|null};
  evidence:unknown[]; omittedEvidence?:number; diagnostic:string;
}
export class DisconnectionDialog {
  private dialog?:HTMLDialogElement;
  private record?:DisconnectionDetails;
  private views:ConnectionView[]=[];
  private origin?:HTMLElement;
  private epoch=0;
  private disposed=false;
  private stopLocale=subscribeLocale(()=>this.refreshLabels());
  constructor(private call:Call,private reconnect:(context:Context)=>Promise<void>,private notify:(text:string)=>void){}
  async open(context:Context) {
    if(this.disposed)return;
    if(document.querySelector('dialog[open]')){this.notify(t('connection.end.finishDialog',{},'请先完成当前对话'));return;}
    const epoch=++this.epoch;
    const origin=document.activeElement instanceof HTMLElement?document.activeElement:undefined;
    const record=await this.call<DisconnectionDetails>('connection_disconnection',{context});
    if(this.disposed||epoch!==this.epoch)return;
    if(document.querySelector('dialog[open]')){this.notify(t('connection.end.finishDialog',{},'请先完成当前对话'));return;}
    this.origin=origin;this.record=record;
    const dialog=document.createElement('dialog');this.dialog=dialog;
    dialog.className='catalog-dialog connection-dialog connection-end-dialog';
    const label=(key:string,fallback:string)=>`<span data-end-label="${key}" data-end-fallback="${fallback}">${e(t('connection.end.'+key,{},fallback))}</span>`;
    dialog.innerHTML=`<header class="catalog-dialog-heading"><h2>${label('title','连接已断开')}</h2></header><section class="connection-prompt-body connection-end-body"><p class="connection-end-target">${e(record.target.name)} · ${e(record.target.username?record.target.username+'@':'')}${e(record.target.endpoint)}</p><h3>${e(record.summary)}</h3><p>${e(record.explanation)}</p>${record.detectedNode?`<p>${label('peer','检测到异常的节点')}：${e(record.detectedNode.name)} · ${e(record.detectedNode.endpoint)}</p>`:''}<dl><dt>${label('detected','检测到断开')}</dt><dd data-end-time></dd><dt>${label('next','下一步')}</dt><dd>${e(record.hint)}</dd></dl><h3>${label('route','断开时的连接路径')}</h3><ol class="connection-end-route"><li>${label('local','本机')}</li>${record.route.map(n=>`<li><span>${e(n.name)}</span><small>${e(n.protocol.toUpperCase())} · ${e(n.endpoint)}</small></li>`).join('')}</ol>${record.omittedNodes?`<p>${label('omitted','部分路径已省略')} · ${record.omittedNodes}</p>`:''}<details><summary>${label('technical','技术详情')}</summary><pre>${e(JSON.stringify({reason:record.reason,evidence:record.evidence,omittedEvidence:record.omittedEvidence,context:record.context},null,2))}</pre></details><p class="hint">${label('addresses','诊断包含连接地址')}</p><p data-end-state class="hint" role="status"></p><p data-end-error class="error-box" role="status" hidden></p></section><footer class="catalog-dialog-footer"><button data-end-copy>${label('copy','复制诊断')}</button><button data-end-close>${label('close','关闭')}</button><button class="primary" data-end-reconnect>${label('reconnect','重新连接')}</button></footer>`;
    dialog.addEventListener('cancel',event=>{event.preventDefault();this.close();});
    dialog.querySelector('[data-end-close]')!.addEventListener('click',()=>this.close());
    dialog.querySelector('[data-end-copy]')!.addEventListener('click',()=>{void this.copy(record,dialog);});
    dialog.querySelector('[data-end-reconnect]')!.addEventListener('click',()=>{void this.retry(record,dialog);});
    document.body.append(dialog);this.refreshLabels();this.apply(this.views);dialog.showModal();
  }
  apply(views:ConnectionView[]) {
    this.views=views;
    if(!this.dialog||!this.record)return;
    const current=views.find(v=>v.serverId===this.record!.context.serverId);
    const same=sameContext(current?.lastDisconnection?.context,this.record.context);
    const busy=current?.state==='connecting';
    this.dialog.querySelector<HTMLButtonElement>('[data-end-reconnect]')!.disabled=!same||busy;
    this.dialog.querySelector('[data-end-state]')!.textContent=!same?t('connection.end.historical',{},'这是上次连接的记录，当前连接或工作区已改变'):busy?t('connection.end.reconnecting',{},'正在重新连接'):'';
  }
  private refreshLabels(){
    if(!this.dialog||!this.record)return;
    for(const node of this.dialog.querySelectorAll<HTMLElement>('[data-end-label]'))node.textContent=t('connection.end.'+node.dataset.endLabel,{},node.dataset.endFallback);
    this.dialog.setAttribute('aria-label',t('connection.end.title',{},'连接已断开'));
    this.dialog.querySelector('[data-end-time]')!.textContent=new Date(this.record.detectedAt).toLocaleString(locale().language,{hour12:false});
    this.apply(this.views);
  }
  private feedback(dialog:HTMLDialogElement,text:string,error=false){
    if(this.dialog!==dialog)return;
    if(!error)dialog.querySelector<HTMLElement>('[data-end-error]')!.hidden=true;
    const node=dialog.querySelector<HTMLElement>(error?'[data-end-error]':'[data-end-state]')!;
    node.hidden=false;node.textContent=text;
  }
  private async copy(record:DisconnectionDetails,dialog:HTMLDialogElement){
    try{await this.call('clipboard_text',{operation:'write',text:record.diagnostic});this.feedback(dialog,t('connection.end.copied',{},'诊断已复制'));}
    catch(error){this.feedback(dialog,t('connection.end.copyFailed',{message:String(error)},'复制失败：{message}'),true);}
  }
  private async retry(record:DisconnectionDetails,dialog:HTMLDialogElement){
    dialog.querySelector<HTMLButtonElement>('[data-end-reconnect]')!.disabled=true;
    try{await this.reconnect(record.context);if(this.dialog===dialog)this.close();}
    catch(error){this.feedback(dialog,String(error),true);this.apply(this.views);}
  }
  close(){
    ++this.epoch;
    const dialog=this.dialog;if(!dialog)return;
    this.dialog=undefined;this.record=undefined;dialog.close();dialog.remove();
    if(this.origin?.isConnected&&!document.querySelector('dialog[open]'))this.origin.focus({preventScroll:true});
    this.origin=undefined;
  }
  dispose(){this.disposed=true;this.close();this.stopLocale();}
}
