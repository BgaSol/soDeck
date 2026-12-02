import {t,ht,subscribeLocale} from './localization.ts';
import {invoke} from '@tauri-apps/api/core';
import {listen,type UnlistenFn} from '@tauri-apps/api/event';
import {sameAction,type TabAction,type TabNavigation} from './tab-navigation';

interface Click {documentGeneration:number;projectionRevision:number;action:TabAction}
/** Latest projection only. Clicks are never queued across a document or target change. */
export class TouchBarUi {
  private unlisten?:UnlistenFn;
  private generation=0;
  private revision=0;
  private published=0;
  private latest?:TabNavigation;
  private desired='';
  private applied='';
  private sending?:Promise<void>;
  private disposed=false;
  private retry?:ReturnType<typeof setTimeout>;
  private failed=false;
  private observer?:MutationObserver;
  private stopLocale=subscribeLocale(()=>this.changed());
  constructor(private read:()=>TabNavigation,private act:(action:TabAction)=>Promise<void>,private notify:(message:string)=>void){}
  async start(){
    this.unlisten=await listen<Click>('touchbar-action',event=>{void this.click(event.payload);});
    if(this.disposed){this.unlisten();return;}
    this.generation=await invoke<number>('touchbar_state');
    if(this.disposed)return;
    this.observer=new MutationObserver(()=>this.changed());
    this.observer.observe(document.body,{subtree:true,childList:true,attributes:true,attributeFilter:['open','hidden','inert']});
    document.addEventListener('visibilitychange',this.visibility);
    window.addEventListener('focus',this.visibility);window.addEventListener('blur',this.visibility);
    this.changed();
    await this.publish();
  }
  private visibility=()=>this.changed();
  changed(){
    if(this.disposed||!this.generation)return;
    const latest=this.read();latest.enabled&&=document.visibilityState!=='hidden';
    const desired=JSON.stringify(latest);if(desired===this.desired)return;
    this.latest=latest;this.desired=desired;this.revision++;void this.publish();
  }
  private publish():Promise<void>{
    if(this.sending)return this.sending;
    this.sending=(async()=>{
      while(!this.disposed&&this.applied!==this.desired){
        const text=this.desired,projection=this.latest,revision=this.revision;
        try{await invoke('touchbar_publish',{documentGeneration:this.generation,projectionRevision:revision,projection});this.applied=text;this.published=revision;this.failed=false;}
        catch(error){this.published=0;if(!this.failed){this.failed=true;this.notify(t("touchbar.could.not.update.touch.bar",{value0:(String(error))},"Touch Bar 更新失败：{value0}"));}clearTimeout(this.retry);this.retry=setTimeout(()=>{void this.publish();},1000);break;}
      }
    })().finally(()=>{this.sending=undefined;});return this.sending;
  }
  private async click(click:Click){
    if(this.disposed||click.documentGeneration!==this.generation||click.projectionRevision!==this.published||this.published!==this.revision)return;
    const latest=this.read();if(!latest.enabled||JSON.stringify(latest)!==this.desired){this.changed();return;}
    if(click.action.kind!=='connect'&&!latest.servers.concat(latest.pages).some(i=>i.enabled&&sameAction(i.action,click.action))&&!(latest.create?.enabled&&sameAction(latest.create.action,click.action)))return;
    try{await this.act(click.action);}catch(error){this.notify(String(error));}finally{this.changed();}
  }
  dispose(){this.stopLocale();this.disposed=true;this.unlisten?.();this.observer?.disconnect();clearTimeout(this.retry);document.removeEventListener('visibilitychange',this.visibility);window.removeEventListener('focus',this.visibility);window.removeEventListener('blur',this.visibility);}
}
