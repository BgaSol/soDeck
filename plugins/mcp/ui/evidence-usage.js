import {t,language} from './localization.js';
import {formatBytes} from './task-presentation.js';

function summary(result){
  const time=new Date(result.measuredAt).toLocaleTimeString(language(),{hour:'2-digit',minute:'2-digit',hour12:false});
  if(result.partial && result.bytes==='0')return t('ui.measureIncomplete',{time},'{time} 统计不完整，无法确定大小。');
  const args={size:formatBytes(result.bytes),count:result.files,time};
  return result.partial
    ?t('ui.measuredPartial',args,'仅统计到 {size} · {count} 个文件 · {time} 统计，部分项目未计入。')
    :t('ui.measured',args,'共 {size} · {count} 个文件 · {time} 统计');
}

export function createEvidenceUsage({owner,read}){
  const details=document.getElementById('directory-details');
  const button=document.getElementById('measure'),status=document.getElementById('usage-status');
  let ticket=0,pending=false,result,error;
  function render(){
    button.disabled=pending;
    button.textContent=error?t('ui.measureRetry',{},'重试统计'):result?t('ui.measureAgain',{},'重新统计'):t('ui.measure',{},'统计大小');
    if(pending)status.textContent=t('ui.measuring',{},'正在统计…');
    else if(error==='busy')status.textContent=t('mcp.usageBusy',{},'正在统计本地证据，请稍后重试。');
    else if(error)status.textContent=t('ui.measureFailed',{},'未能统计，可重试。');
    else status.textContent=result?summary(result):'';
  }
  function reset(){
    ticket++;pending=false;result=error=undefined;render();
  }
  button.onclick=async()=>{
    const epoch=owner();
    if(epoch===null || !details.open || pending)return;
    const request=++ticket;
    const current=()=>epoch===owner() && request===ticket && details.open;
    pending=true;error=result=undefined;render();
    try{
      const value=await read({action:'evidenceUsage'},current);
      if(!current())return;
      if(!formatBytes(value?.bytes) || !Number.isSafeInteger(value.files) || value.files<0 ||
        !Number.isSafeInteger(value.measuredAt) || typeof value.partial!=='boolean')throw new Error('invalidUsage');
      result=value;
    }catch(e){
      if(current())error=e.data?.code==='busy'?'busy':'failed';
    }finally{
      if(current()){pending=false;render();}
    }
  };
  // A close and immediate reopen can coalesce into one toggle event.
  new MutationObserver(changes=>{
    if(changes.some(change=>change.oldValue!==null))reset();
  }).observe(details,{attributeFilter:['open'],attributeOldValue:true});
  render();
  return {render,close(){details.open=false;reset();}};
}
