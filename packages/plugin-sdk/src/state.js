let surfaceReady=false;
addEventListener('sodeck:mount',()=>{surfaceReady=false;});
addEventListener('sodeck:surfaceReady',()=>{surfaceReady=true;});
const bytes=value=>new TextEncoder().encode(JSON.stringify(value)).length;
const revision=value=>typeof value==='string'&&/^(0|[1-9]\d{0,19})$/.test(value)&&BigInt(value)<=18446744073709551615n;
const identity=record=>JSON.stringify([record.topic,record.producer,record.key]);
function validRecord(r){
  if(!r||typeof r.topic!=='string'||typeof r.key!=='string'||!revision(r.revision)||typeof r.present!=='boolean'||!['core','plugin'].includes(r.producer?.kind)||r.present!==Object.hasOwn(r,'value'))throw new Error('共享记录格式无效');
}
const closed=()=>Object.assign(new Error('共享状态挂载已结束'),{code:'surfaceClosed'});
const expired=()=>new Error('共享状态租约已到期');

export class SharedState {
  constructor(mount) {
    this.context=mount.context;
    this.watches=new Map();
    this.owned=new Set();
    this.waiters=[];
    this.disposed=false;
    this.events=new AbortController();
    const options={signal:this.events.signal};
    addEventListener('sodeck:surfaceReady',()=>{
      for(const resolve of this.waiters.splice(0))resolve();
      for(const watch of this.owned)if(!watch.started)void watch.start();
    },options);
    addEventListener('sodeck:stateChanged',event=>{
      const frame=event.detail.data;
      this.watches.get(frame?.clientSubscriptionId)?.receive(frame);
    },options);
    addEventListener('sodeck:resumed',()=>{
      for(const watch of this.watches.values())watch.checkLease();
    },options);
    for(const type of ['sodeck:unmount','sodeck:contextChanged','sodeck:mount']){
      addEventListener(type,()=>this.dispose(),options);
    }
  }
  async request(op,input={}) {
    if(this.disposed)throw closed();
    if(!surfaceReady)await new Promise(resolve=>this.waiters.push(resolve));
    if(this.disposed)throw closed();
    return sodeck.request('state',{...input,op,expectedContext:this.context});
  }
  watch(filter,change) {
    if(this.disposed)throw closed();
    const watch=new Watch(this,filter,change);
    this.owned.add(watch);
    if(surfaceReady)void watch.start();
    return watch;
  }
  dispose() {
    if(this.disposed)return;
    this.events.abort();
    for(const watch of this.owned)watch.dispose();
    this.disposed=true;
    for(const resolve of this.waiters.splice(0))resolve();
  }
}

class Watch {
  constructor(client,filter,change) {
    Object.assign(this,{client,filter,change,records:new Map(),active:false,disposed:false,epoch:0,retry:0});
  }
  // Renewal must follow the ACK for the revision it advertises. Retiring an
  // ID cancels queued work, even when a previous reply is still outstanding.
  controlRequest(op,input) {
    const epoch=this.epoch;
    const run=this.control.then(()=>{
      if(epoch===this.epoch)return this.client.request(op,input);
    });
    this.control=run.catch(()=>{});
    return run;
  }
  get valid() {
    return this.active && Date.now()<this.expiresAt && performance.now()<this.expires;
  }
  async start() {
    if(this.disposed||this.client.disposed)return;
    const epoch=++this.epoch;
    this.started=true;
    this.control=Promise.resolve();
    this.clientId=crypto.randomUUID();
    this.client.watches.set(this.clientId,this);
    try {
      const initial=await this.client.request('subscribe',{clientSubscriptionId:this.clientId,filter:this.filter});
      if(epoch!==this.epoch)return;
      this.id=initial.subscriptionId;
      this.scope=initial.scope;
      this.revision=initial.revision;
      const records=[...initial.records];
      let cursor=initial.nextCursor;
      while(cursor) {
        const page=await this.client.request('list',{cursor});
        if(epoch!==this.epoch)return;
        if(page.revision!==this.revision)throw new Error('共享快照修订失步');
        records.push(...page.records);
        cursor=page.nextCursor;
        if(bytes(records)>4*1024*1024)throw new Error('共享快照超限');
      }
      for(const record of records)validRecord(record);
      this.records=new Map(records.map(r=>[identity(r),r]));
      // The first live frame can arrive before the confirmation reply.
      this.setLease(initial.leaseMs);
      this.active=true;
      await this.renew();
      if(epoch!==this.epoch)return;
      this.retry=0;
      this.notify();
    }catch(error){if(epoch===this.epoch)this.reset(error);}
  }
  notify() {
    const epoch=this.epoch;
    queueMicrotask(()=>{
      if(epoch===this.epoch)this.change(this.valid?{scope:this.scope,revision:this.revision,records:[...this.records.values()]}:null);
    });
  }
  setLease(ms) {
    if(!Number.isSafeInteger(ms)||ms<=0)throw new Error('共享状态租约无效');
    this.expires=performance.now()+ms;
    this.expiresAt=Date.now()+ms;
  }
  checkLease() {
    if(!this.active)return;
    if(!this.valid)return this.reset(expired());
    clearTimeout(this.leaseTimer);
    const left=Math.min(this.expires-performance.now(),this.expiresAt-Date.now());
    this.leaseTimer=setTimeout(()=>this.checkLease(),Math.max(1,Math.ceil(left)));
  }
  async renew() {
    const epoch=this.epoch;
    if(!this.valid)return this.reset(expired());
    try {
      const result=await this.controlRequest('subscribe',{
        clientSubscriptionId:this.clientId,filter:this.filter,acknowledgedRevision:this.revision
      });
      if(epoch!==this.epoch)return;
      if(!this.valid)return this.reset(expired());
      this.setLease(result.leaseMs);
      this.checkLease();
      this.renewTimer=setTimeout(()=>this.renew(),30000);
    }catch(error){if(epoch===this.epoch)this.reset(error);}
  }
  receive(frame){
    if(this.disposed)return;
    if(this.active&&!this.valid)return this.reset(expired());
    try{
      if(frame.resetRequired){this.reset(new Error('共享状态需要重新同步'));return;}
      if(!this.valid||frame.subscriptionId!==this.id||JSON.stringify(frame.context)!==JSON.stringify(this.client.context)||!revision(frame.fromRevision)||!revision(frame.toRevision)||!Number.isInteger(frame.part)||!Number.isInteger(frame.parts)||frame.parts<1||frame.parts>4096||frame.part<0||frame.part>=frame.parts)throw new Error('共享批次格式或归属无效');
      const final=frame.part+1===frame.parts;
      let applied;
      if(this.lastBatch===frame.batchId && frame.toRevision===this.revision){if(final)applied=this.revision;}
      else{
        if(frame.fromRevision!==this.revision||BigInt(frame.toRevision)<=BigInt(frame.fromRevision))throw new Error('共享批次游标失步');
        if(!this.batch)this.batch={id:frame.batchId,to:frame.toRevision,parts:frame.parts,frames:[],bytes:0};
        const batch=this.batch;
        if(batch.id!==frame.batchId||batch.to!==frame.toRevision||batch.parts!==frame.parts||frame.part>batch.frames.length)throw new Error('共享批次分帧失步');
        if(frame.part<batch.frames.length){if(JSON.stringify(batch.frames[frame.part])!==JSON.stringify(frame.changes))throw new Error('重试帧内容已改变');}
        else{batch.bytes+=bytes(frame);if(batch.bytes>1024*1024)throw new Error('共享变化积压超限');batch.frames.push(frame.changes);}
        if(final){
          const next=new Map(this.records);let scope=this.scope;
          for(const changes of batch.frames)for(const change of changes){
            if(change.op==='scope')scope=change.scope;
            else{validRecord(change.record);if(change.op==='put'&&change.record.present)next.set(identity(change.record),change.record);else if(change.op==='remove'&&!change.record.present)next.delete(identity(change.record));else throw new Error('共享变化无效');}
          }
          this.records=next;this.scope=scope;this.revision=batch.to;this.lastBatch=batch.id;this.batch=undefined;applied=this.revision;this.notify();
        }
      }
      const epoch=this.epoch;
      void this.controlRequest('ack',{subscriptionId:this.id,batchId:frame.batchId,part:frame.part,...(applied?{appliedRevision:applied}:{})}).catch(error=>{if(epoch===this.epoch&&!this.disposed)this.reset(error);});
    }catch(error){this.reset(error);}
  }
  retire() {
    ++this.epoch;
    this.active=false;
    this.batch=this.lastBatch=undefined;
    this.records.clear();
    clearTimeout(this.leaseTimer);
    clearTimeout(this.renewTimer);
    clearTimeout(this.retryTimer);
    // Core retires the client ID even if the initial subscribe arrives later.
    if(this.client.watches.delete(this.clientId)&&surfaceReady){
      void this.client.request('unsubscribe',{clientSubscriptionId:this.clientId}).catch(()=>{});
    }
  }
  reset(error) {
    if(this.disposed)return;
    this.retire();
    this.notify();
    const code=error.data?.code??error.code;
    if(['surfaceClosed','staleContext','scopeClosed','sourceStopped','invalidParams'].includes(code))return;
    this.retryTimer=setTimeout(()=>this.start(),Math.min(5000,1000*2**this.retry++));
  }
  dispose() {
    if(this.disposed)return;
    this.disposed=true;
    this.retire();
    this.client.owned.delete(this);
  }
}
