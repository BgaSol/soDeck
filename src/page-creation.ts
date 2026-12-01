import {sameContext, type TabTarget} from './tab-navigation';
import type {Context} from './workspaces';

export interface ActionDefinition { command:string;key:string;title:string;available:boolean;reason?:string }
export interface ActionResult {commandId?:string;command?:string;groupId?:string;hostId?:string;status:'pending'|'completed'|'failed'|'invalidated'|'unknown';requestId:string;context:Context;viewId?:string;error?:string}
interface Pending extends ActionResult {focusEpoch?:number;submission?:Record<string,unknown>;submitting?:boolean}

/** Observes the core's original receipts; never creates pages or replays a new intent. */
export class PageCreation {
  private pending=new Map<string,Pending>();
  private timer?:ReturnType<typeof setTimeout>;
  private polling=false;
  private disposed=false;
  private resume=()=>this.schedule();
  constructor(private command:(args:Record<string,unknown>)=>Promise<ActionResult>,private completed:(result:ActionResult,epoch?:number)=>Promise<void>,private changed:()=>void,private notify:(message:string)=>void){document.addEventListener('visibilitychange',this.resume);}
  state(target:TabTarget){return [...this.pending.values()].find(p=>sameContext(p.context,target.context)&&p.hostId===target.hostId&&p.groupId===target.groupId);}
  focusEpoch(context:Context){return [...this.pending.values()].find(p=>sameContext(p.context,context))?.focusEpoch;}
  restore(receipts:ActionResult[],contexts:Context[]){
    for(const [id,p] of this.pending)if(!contexts.some(c=>sameContext(c,p.context)))this.pending.delete(id);
    for(const p of receipts)if(!this.pending.has(p.requestId))this.pending.set(p.requestId,this.normalize(p));
    this.schedule();
  }
  async create(target:TabTarget,action:ActionDefinition,focusEpoch:number){
    if(this.disposed||this.state(target))return;
    const requestId=crypto.randomUUID();
    const submission={op:'submit',expectedContext:target.context,expectedTabTarget:target,requestId,name:action.command,actionKey:action.key,groupId:target.groupId};
    const pending:Pending={status:'pending',requestId,context:target.context,hostId:target.hostId,groupId:target.groupId,command:action.command,focusEpoch,submission,submitting:true};
    this.pending.set(requestId,pending);this.changed();
    try{await this.finish(await this.command(submission),focusEpoch);}
    catch(error){
      this.notify(String(error));
      if((error as {code?:string}).code)this.pending.delete(requestId);
      else try{await this.finish(await this.command({op:'get',expectedContext:target.context,requestId}),focusEpoch);}
      catch(statusError){if(['staleContext','sourceStopped'].includes((statusError as {code?:string}).code??''))this.pending.delete(requestId);}
    }finally{pending.submitting=false;const current=this.pending.get(requestId);if(current)current.submitting=false;this.changed();this.schedule();}
  }
  private normalize(result:ActionResult):ActionResult {return {...result,error:typeof result.error==='object'?(result.error as {message?:string})?.message:result.error};}
  private async finish(input:ActionResult,epoch?:number){
    if(this.disposed)return;
    const result=this.normalize(input),previous=this.pending.get(result.requestId);
    if(result.status==='pending'){this.pending.set(result.requestId,{...previous,...result,focusEpoch:epoch??previous?.focusEpoch});return;}
    this.pending.delete(result.requestId);
    await this.completed(result,epoch??previous?.focusEpoch);
  }
  private schedule(){clearTimeout(this.timer);if(this.disposed||document.hidden||this.polling||!this.pending.size)return;this.timer=setTimeout(()=>{void this.poll();},1000);}
  private async poll(){
    this.polling=true;
    try{for(const p of [...this.pending.values()].slice(0,8)){
      if(this.disposed||document.hidden)break;
      if(p.submitting)continue;
      this.pending.delete(p.requestId);this.pending.set(p.requestId,p);
      try{const result=await this.command({op:'get',expectedContext:p.context,requestId:p.requestId,commandId:p.commandId});if(this.pending.has(p.requestId))await this.finish(result,p.focusEpoch);}
      catch(error){
        const code=(error as {code?:string}).code;
        if(code==='notFound'&&p.submission){try{await this.finish(await this.command(p.submission),p.focusEpoch);}catch(retryError){if((retryError as {code?:string}).code)this.pending.delete(p.requestId);}continue;}
        if(['staleContext','sourceStopped'].includes(code??''))this.pending.delete(p.requestId);
        const message=String(error);if(p.error!==message){p.error=message;this.notify(message);}
      }
    }}finally{this.polling=false;this.changed();this.schedule();}
  }
  dispose(){this.disposed=true;clearTimeout(this.timer);document.removeEventListener('visibilitychange',this.resume);this.pending.clear();}
}
