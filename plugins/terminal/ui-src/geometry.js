// Local measurement and queued SSH resize are separate operations.
export function createGeometry(terminal,fit,host,{allowed,send,enqueue,error}){
  let desired,last,frame,job,done,reject,queued=false,epoch=0,failed=false,retries=0,timer;
  function measure(retry=false){
    if(retry){failed=false;retries=0;}
    if(job)return job;
    job=new Promise((resolve,fail)=>{done=resolve;reject=fail;});
    frame=requestAnimationFrame(()=>{
      const resolve=done,fail=reject;frame=job=done=reject=undefined;
      try{
        if(!allowed()||host.clientWidth<20||host.clientHeight<20){resolve();return;}
        fit.fit();const cols=Math.min(1000,terminal.cols),rows=Math.min(500,terminal.rows);
        if(cols!==terminal.cols||rows!==terminal.rows)terminal.resize(cols,rows);
        if(desired?.cols!==cols||desired?.rows!==rows){failed=false;retries=0;}
        desired={cols,rows};queue();resolve(desired);
      }catch(e){fail(e);}
    });
    return job;
  }
  function queue(){
    if(queued||timer||failed||!desired||!send()||!allowed()||(desired.cols===last?.cols&&desired.rows===last?.rows))return;
    queued=true;const ticket=epoch;
    enqueue(async()=>{
      if(ticket!==epoch)return;queued=false;
      if(!send()||!allowed()||!desired)return;
      const target=desired;if(target.cols===last?.cols&&target.rows===last?.rows)return;
      await send()(target);
      if(ticket===epoch){last=target;retries=0;}
    }).catch(e=>{
      if(ticket!==epoch)return;
      if(e.data?.code==='resourceBusy'&&retries++<3)timer=setTimeout(()=>{timer=undefined;queue();},40*2**retries);
      else{failed=true;error(e);}
    }).finally(()=>{if(ticket===epoch)queue();});
  }
  function stop(){
    epoch++;cancelAnimationFrame(frame);clearTimeout(timer);done?.();
    frame=job=done=reject=timer=desired=last=undefined;queued=false;failed=false;retries=0;
  }
  return {measure,stop,accepted(size){last=size;}};
}
