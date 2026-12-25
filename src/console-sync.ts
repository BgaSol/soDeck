import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type Change = 'application' | 'plugins' | 'updates' | 'messages' | 'logs';
interface Batch {
  registration: string;
  windowId: string;
  sequence: number;
  domains: Change[];
}

/** One document owns a registration. Acknowledgement covers receipt, not reads. */
export class ConsoleSync {
  private readonly registration = crypto.randomUUID();
  private sequence = 0;
  private unlisten?: UnlistenFn;
  private registering?: Promise<void>;
  private subscribed: boolean | undefined = false;
  private registered = false;
  private logs = false;
  private changingLogs = false;
  private disposed = false;

  constructor(private windowId: string, private invalidate: (domains: Change[]) => void,
    private activeLogs: (active:boolean) => void, private problem: (error?:string) => void) {}

  register() {
    if(this.disposed)return Promise.resolve();
    if(this.registering)return this.registering;
    return this.registering=this.connect().finally(()=>{this.registering=undefined;});
  }

  private async connect() {
    try {
      if(!this.unlisten) {
        const stop=await listen<Batch>('console-changed',({payload})=>this.receive(payload));
        if(this.disposed){stop();return;}
        this.unlisten=stop;
      }
      await invoke('register_console',{registration:this.registration});
      if(this.disposed)return;
      this.registered=true;
      this.problem();
      void this.syncLogs();
    } catch(error) {
      if(!this.disposed)this.problem(String(error));
    }
  }

  private receive(batch: Batch) {
    const {registration,windowId,sequence,domains}=batch;
    if(this.disposed||registration!==this.registration||windowId!==this.windowId)return;
    if(sequence>this.sequence){
      this.sequence=sequence;
      this.invalidate(domains);
    }
    // Failure leaves the original sequence pending in the core.
    void invoke('console_ack',{registration,sequence}).catch(()=>{});
  }

  watchLogs(active: boolean) {
    if(this.logs===active)return;
    this.logs=active;
    if(!active)this.activeLogs(false);
    void this.syncLogs();
  }

  private async syncLogs() {
    if(!this.registered||this.changingLogs||this.disposed)return;
    this.changingLogs=true;
    try {
      while(this.logs!==this.subscribed&&!this.disposed){
        const active=this.logs;
        await invoke('console_logs',{registration:this.registration,active});
        this.subscribed=active;
      }
      // Subscribe before the activating read, even on rapid tab changes.
      if(!this.disposed)this.activeLogs(this.logs);
    } catch(error) {
      // The native command may have succeeded before its reply was lost.
      this.subscribed=undefined;
      if(!this.disposed)this.problem(String(error));
    } finally { this.changingLogs=false; }
  }

  dispose() {
    this.disposed=true;
    this.unlisten?.();
  }
}
