import type { ConfigurationWatch, ObserveConfiguration, Operation } from './close';
import { writeRejection, type Catalog, type Change, type ChangePreview, type ServerApi } from './server-api';
import { t } from './localization';

export type SavePhase = 'checking' | 'writing' | 'accepted' | 'unknown';
export type SaveResult =
  | {kind:'saved'; id:string|null; catalog?:Catalog}
  | {kind:'review'; preview:ChangePreview}
  | {kind:'rejected'; message:string};

const waitMs = 3000;

// A timeout only gives up waiting for a read. It never cancels a write.
export async function readWithin<T>(read:Promise<T>):Promise<T> {
  let timer:ReturnType<typeof setTimeout>|undefined;
  try {
    return await Promise.race([read,new Promise<never>((_,reject)=>{
      timer=setTimeout(()=>reject(new Error(t('connectionChange.readTimeout'))),waitMs);
    })]);
  } finally {clearTimeout(timer);}
}

/** Lives for one click. Only submit sends a write. All recovery is read-only. */
export class ServerSave {
  phase:SavePhase='checking';
  private requestId?:string;
  private watch?:ConfigurationWatch;
  private recovering=false;
  private timer?:ReturnType<typeof setTimeout>;
  private generation=0;
  private stopped=false;
  reading=false;
  constructor(private api:ServerApi,private observe:ObserveConfiguration|undefined,
    private update:()=>void,private finish:(result:SaveResult)=>void) {}

  get busy(){return this.phase==='writing'||this.phase==='accepted';}
  get canCheck(){return !!this.watch||!!this.requestId;}

  stop(){
    if(this.stopped)return;
    this.stopped=true;
    this.reset();
    this.watch?.stop();
  }
  private reset(){
    clearTimeout(this.timer);
    this.generation++;
    this.reading=false;
  }
  private end(result:SaveResult){
    if(this.stopped)return;
    this.stop();
    this.finish(result);
  }
  private unknown(){
    if(this.stopped)return;
    this.reset();
    this.phase='unknown';
    this.update();
  }
  submit(revision:number,change:Change,preview:ChangePreview){
    if(this.stopped||this.phase!=='checking')return;
    this.phase='writing';
    this.update();
    this.timer=setTimeout(()=>this.recover(),waitMs);
    if(!preview.targets.length){
      this.api.change(revision,change).then(result=>{
        if(!result?.catalog){this.unknown();return;}
        this.end({kind:'saved',id:result.selectedId,catalog:result.catalog});
      },error=>this.writeFailed(error));
      return;
    }
    if(!this.observe){
      this.end({kind:'rejected',message:t('servers.connection.service.is.not.ready',{},'连接服务尚未就绪')});
      return;
    }
    this.requestId=crypto.randomUUID();
    this.api.apply(this.requestId,revision,change,preview.targets).then(result=>{
      if(this.stopped||this.watch)return;
      if(result?.state==='requiresReview' && result.preview)this.end({kind:'review',preview:result.preview});
      else if(result?.state==='accepted' && result.operation)this.accept(result.operation);
      else this.recover();
    },error=>this.writeFailed(error));
  }
  private recover(){
    if(this.recovering||this.stopped||this.watch)return;
    this.recovering=true;
    void this.check(true);
  }
  private writeFailed(reason:unknown){
    if(this.stopped||this.watch)return;
    const message=writeRejection(reason);
    if(message!==undefined)this.end({kind:'rejected',message});
    else this.recover();
  }
  private accept(op:Operation){
    if(this.stopped||this.watch)return;
    try {this.watch=this.observe!(op,next=>this.progress(next));}
    catch {this.unknown();return;}
    this.requestId=undefined;
    this.progress(this.watch.current);
  }
  private progress(op:Operation){
    if(this.stopped)return;
    this.reset();
    const apply=op.configurationApply;
    if(apply?.saved){
      this.end({kind:'saved',id:apply.selectedId});
    } else if(op.phase==='aborted'){
      this.end({kind:'rejected',message:op.error||t('connectionChange.cancelled')});
    } else if(op.phase==='expired'||op.phase==='completed'||op.adoptedBy){
      this.watch?.stop();
      this.watch=undefined;
      this.unknown();
    } else {
      this.phase='accepted';
      // No polling while a user is deciding or a failed step awaits retry.
      if(op.phase==='preparing'||(op.phase==='deciding'&&op.decision))
        this.timer=setTimeout(()=>void this.check(true),waitMs);
      this.update();
    }
  }
  async check(retry=false){
    if(this.stopped||this.reading)return;
    if(!this.canCheck){this.unknown();return;}
    this.reset();
    const generation=this.generation;
    this.reading=true;
    this.update();
    const read=this.watch?this.watch.check():this.api.applyRequest(this.requestId!);
    const op=await readWithin(read).catch(()=>undefined);
    if(this.stopped||generation!==this.generation)return;
    this.reading=false;
    if(op){
      if(!this.watch)this.accept(op);
      else {
        // A new revision already reached progress via the coordinator.
        this.phase='accepted';
        this.update();
      }
    } else if(retry){
      this.timer=setTimeout(()=>void this.check(),2000);
      this.update();
    } else this.unknown();
  }
}
