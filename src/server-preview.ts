import type { AffectedConnection, ChangePreview, Draft } from './server-api';
import type { ConnectionView } from './connections';
import { readWithin } from './server-save';

type Connection = Pick<ConnectionView,'attemptId'|'serverId'|'windowId'|'endpoint'|'context'>;

function sameConnection(a:Connection,b:Connection){
  return a.attemptId===b.attemptId && a.serverId===b.serverId && a.windowId===b.windowId &&
    a.endpoint===b.endpoint && a.context?.workspaceId===b.context?.workspaceId &&
    a.context?.serverId===b.context?.serverId && a.context?.connectionId===b.context?.connectionId &&
    a.context?.generation===b.context?.generation;
}

// Progress and traffic counters do not affect which attempts could be replaced.
export function connectionsChanged(before:ConnectionView[],after:ConnectionView[]){
  const active=(v:ConnectionView)=>v.state==='connecting'||v.state==='connected';
  const previous=new Map(before.filter(active).map(v=>[v.attemptId,v]));
  const current=after.filter(active);
  return previous.size!==current.length || current.some(v=>{
    const old=previous.get(v.attemptId);
    return !old||old.state!==v.state||!sameConnection(old,v);
  });
}

// Core returns a stable order. Never confirm a new attempt by count alone.
export function sameImpact(shown:AffectedConnection[],actual:AffectedConnection[]){
  return shown.length===actual.length && shown.every((v,i)=>sameConnection(v,actual[i]));
}

export function readyForPreview(d:Draft,proxy:boolean){
  return !!d.host.trim() && /^\d+$/.test(d.port) && +d.port>0 && +d.port<=65535 &&
    (proxy && d.authType==='none'||!!d.username.trim()) &&
    (proxy || !d.routed || d.route.length>0 && d.route.every(step=>step.kind==='ssh'?step.serverId:step.proxyId));
}

export type Impact =
  | {state:'incomplete'|'pending'}
  | {state:'failed'; message?:string}
  | {state:'ready';targets:AffectedConnection[]};

/** Each editor owns one debounce timer and keeps only the latest pending read. */
export class ConnectionPreview {
  impact:Impact={state:'pending'};
  private generation=0;
  private timer?:ReturnType<typeof setTimeout>;
  private running=false;
  private queued=false;

  constructor(private read:()=>Promise<ChangePreview>,private render:()=>void){}

  pause(){
    clearTimeout(this.timer);
    this.queued=false;
    this.generation++;
  }
  schedule(ready:boolean,delay=180){
    this.pause();
    this.impact={state:ready?'pending':'incomplete'};
    if(ready)this.timer=setTimeout(()=>void this.refresh(),delay);
  }
  private async refresh(){
    if(this.running){this.queued=true;return;}
    const generation=this.generation;
    this.running=true;
    try {
      const result=await readWithin(this.read());
      if(generation===this.generation)this.impact={state:'ready',targets:result.targets};
    } catch (error) {
      if(generation===this.generation)this.impact={state:'failed',message:typeof error==='string'?error:undefined};
    } finally {
      this.running=false;
      if(generation===this.generation)this.render();
      if(this.queued){
        this.queued=false;
        void this.refresh();
      }
    }
  }
}
