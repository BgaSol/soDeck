import {t,htmlT} from './localization.js';
import {outputText} from './task-presentation.js';
function setText(el,value){value=String(value ?? '');if(el.textContent!==value)el.textContent=value;}
export function createOutputReader({request,valid,belongs}) {
  const $=id=>document.getElementById(id);
  let taskId, sequence=0, mode='history', cursor='0', pages=[], page, seen='0', latestBytes='0', loading=false, retry;
  function paint() {
    $('previous').textContent=mode==='latest'?t("ui.read.from.beginning",{},"从头查看"):t("ui.previous.page",{},"上一页");
    $('previous').disabled=loading || (mode==='history' && !pages.length);
    $('next').disabled=loading || mode==='latest' || !page?.hasMore;
    $('latest').disabled=loading;
    setText($('page-number'),mode==='latest'?t("ui.latest.page",{},"最近一页"):t('tasks.page',{count:pages.length+1},'第 {count} 页'));
    setText($('output-title'),mode==='latest'?t("ui.recent.output",{},"最近输出"):t("ui.output",{},"输出"));
    $('output-new').hidden=!page || BigInt(latestBytes)<=BigInt(seen);
  }
  async function read(nextMode,nextCursor,nextPages) {
    if(!taskId || valid()===null)return;
    const id=taskId, ticket=++sequence, context=valid();
    loading=true;retry=()=>read(nextMode,nextCursor,nextPages);paint();
    $('output-error').hidden=true;$('output-retry').hidden=true;
    try {
      const result=await request({action:'task',taskId:id,...(nextMode==='latest'?{tail:true}:{cursor:nextCursor})},()=>ticket===sequence);
      if(ticket!==sequence || taskId!==id || context!==valid())return;
      if(!belongs(result) || result.taskId!==id || !result.output)throw new Error(t("ui.no.output.page.returned.retry",{},"未返回输出页，请重试。"));
      mode=nextMode;cursor=nextCursor;pages=nextPages;page=result.output;seen=page.savedBytes || result.outputInfo?.savedBytes || '0';
      latestBytes=BigInt(latestBytes)>BigInt(seen)?latestBytes:seen;
      const text=outputText(page) || t("ui.no.output.yet",{},"暂时没有输出。");
      setText($('detail-output'),text);$('detail-output').scrollTop=mode==='latest'?$('detail-output').scrollHeight:0;
    } catch(error) {
      if(ticket===sequence && taskId===id && context===valid()) {setText($('output-error'),t("ui.output.read.failed",{},"输出读取失败：")+(error.message || error));$('output-error').hidden=false;$('output-retry').hidden=false;}
    } finally {
      if(ticket===sequence) {loading=false;paint();}
    }
  }
  $('next').onclick=()=>{if(!loading && page?.hasMore)void read('history',page.nextCursor,[...pages,cursor]);};
  $('previous').onclick=()=>{if(!loading)void (mode==='latest'?read('history','0',[]):read('history',pages.at(-1),pages.slice(0,-1)));};
  $('latest').onclick=()=>{if(!loading)void read('latest','0',[]);};
  $('output-retry').onclick=()=>{if(!loading)void retry?.();};
  return {
    localize:paint,
    open(task) {
      this.close();taskId=task.kind==='exec'?task.taskId:null;
      setText($('detail-output'),t("ui.waiting.for.output",{},"等待读取输出"));latestBytes=task.outputInfo?.savedBytes || '0';paint();
      if(task.kind==='exec')void read('history','0',[]);
    },
    update(task) {latestBytes=task.outputInfo?.savedBytes || latestBytes;paint();},
    suspend() {sequence++;loading=false;},
    resume() {paint();if(taskId && !page)void read('history','0',[]);},
    close() {sequence++;taskId=null;mode='history';cursor='0';pages=[];page=null;seen=latestBytes='0';loading=false;retry=null;$('output-error').hidden=true;$('output-retry').hidden=true;$('output-new').hidden=true;}
  };
}

