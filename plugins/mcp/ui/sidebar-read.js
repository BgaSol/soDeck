import {t} from './localization.js';

const invalid=()=>new Error(t('ui.target.state.snapshot.is.invalid.refresh.to.retry',{},'目标状态快照无效，请刷新。'));

// One Surface shares two host slots. A complete local projection (including
// continuations) owns one slot until its last request settles.
export function createSidebarReads(owner) {
  let active=0;
  const queue=[];
  function drain(){
    while(active<2 && queue.length){
      const {run,resolve,reject}=queue.shift();
      active++;
      run().then(resolve,reject).finally(()=>{active--;drain();});
    }
  }
  return (query,current=()=>true)=>{
    const epoch=owner();
    const run=async()=>{
      const request=async params=>{
        if(epoch===null || epoch!==owner() || !current())throw new Error('staleContext');
        return sodeck.request('read',params);
      };
      let result=await request(query);
      if(result?.part===undefined)return result;
      const {id}=result,encoder=new TextEncoder();
      let text='',offset=0;
      for(;;){
        if(typeof result.part!=='string' || !result.part || result.id!==id || result.offset!==offset)throw invalid();
        text+=result.part;offset+=encoder.encode(result.part).length;
        if(offset>512*1024)throw invalid();
        if(result.next===null)return JSON.parse(text);
        if(result.next!==offset)throw invalid();
        result=await request({action:'part',id,offset});
      }
    };
    return new Promise((resolve,reject)=>{
      queue.push({run,resolve,reject});
      drain();
    });
  };
}
