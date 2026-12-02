import {t,htmlT} from './localization.js';
const labels = {
  get opening(){return t("ui.starting",{},"正在启动");}, get running(){return t("ui.running",{},"执行中");}, get committing(){return t("ui.committing",{},"正在提交");}, get completed(){return t("ui.finished",{},"已结束");},
  get cancelled(){return t("ui.cancelled",{},"已取消");}, get failed(){return t("ui.execution.failed",{},"执行失败");}, get unavailable(){return t("ui.result.unavailable",{},"结果不可用");}, get unknown(){return t("ui.result.unknown",{},"结果未知");},
  get rejected(){return t("ui.not.accepted",{},"未接纳");}, get pending(){return t("ui.waiting.for.acceptance",{},"等待接纳");}
};
const errorText = error => error ? String(error.message || error.code || error) : '';
const brief = value => Array.from(value).slice(0,160).join('')+(Array.from(value).length>160?'…':'');
const time = value => Number.isFinite(value) ? new Date(value).toLocaleTimeString(globalThis.sodeck?.locale?.language||'zh-CN',{hour12:false}) : t("ui.time.not.provided",{},"时间未提供");

export function formatBytes(value) {
  if(typeof value!=='string' || !/^\d{1,20}$/.test(value))return null;
  const bytes=BigInt(value), units=['B','KiB','MiB','GiB','TiB','PiB','EiB'];
  let unit=1n,index=0;
  while(bytes>=unit*1024n && index<units.length-1){unit*=1024n;index++;}
  if(!index)return bytes+' B';
  let tenths=(bytes*10n+unit/2n)/unit;
  if(tenths>=10240n && index<units.length-1){unit*=1024n;index++;tenths=(bytes*10n+unit/2n)/unit;}
  return tenths/10n+(tenths%10n?'.'+tenths%10n:'')+' '+units[index];
}
export function outputText(page) {
  return [page?.terminal,page?.stdout,page?.stderr?t("ui.standard.error",{},"标准错误：\n")+page.stderr:''].filter(Boolean).join('\n');
}
export function preview(page) {
  const text=outputText(page);
  if(!text)return t("ui.no.output.yet",{},"暂时没有输出。");
  const tail=text.trimEnd().split('\n').slice(-3).join('\n'),encoder=new TextEncoder();
  let value='',bytes=0;
  for(const char of Array.from(tail).reverse()){
    const size=encoder.encode(char).length;if(bytes+size>1021)return '…'+value;
    value=char+value;bytes+=size;
  }
  return value;
}

export function presentTask(task,now) {
  const native=task.native || {},saved=task.evidence || {},download=task.kind==='download',upload=task.kind==='upload',fileTask=download || upload;
  const state=native.state || native.admission || 'pending';
  const unknown=['unknown','unavailable'].includes(state);
  const executionError=errorText(native.error), evidenceError=errorText(saved.error),cleanupError=errorText(task.cleanupError);
  const failed=['failed','rejected'].includes(state) || Boolean(native.exitCode) || Boolean(native.exitSignal) || Boolean(executionError);
  let label=labels[state] || t("ui.unknown.state",{},"状态未知");
  if(download && state==='completed')label=t("ui.download.finished",{},"下载已结束");
  if(task.phase==='finalizing')label=t("ui.finalizing",{},"正在收尾");
  else if(task.cancelRequested && !task.done)label=t("ui.cancellation.requested",{},"已请求取消");
  if(native.exitCode!=null)label+=t("ui.exit.code",{}," · 退出码 ")+native.exitCode;
  if(native.exitSignal)label+=t("ui.exit.signal",{}," · 退出信号 ")+native.exitSignal;
  const commit=task.file?.commitState || native.transfer?.commitState;
  if(fileTask && !task.done && ['preparing','transferring','finalizing','committing'].includes(native.transfer?.phase))label={get preparing(){return t("ui.preparing",{},"正在准备");},transferring:upload?t("ui.uploading",{},"上传中"):t("ui.downloading",{},"下载中"),get finalizing(){return t("ui.bytes.transferred.verifying.and.saving",{},"字节已传完，正在校验与保存");},get committing(){return t("ui.bytes.transferred.saving",{},"字节已传完，正在保存");}}[native.transfer.phase];
  if(fileTask)label=commit==='committed'?(upload?t("ui.uploaded",{},"已上传"):t("ui.file.saved",{},"文件已保存")):commit==='unknown'?t("ui.result.needs.verification",{},"结果待核对"):commit==='notCommitted'?t("ui.not.committed",{},"未提交"):state==='committing'?t("ui.committing",{},"正在提交"):label;
  const execution={label,tone:failed?'error':unknown || state==='cancelled' || (fileTask && ['unknown','notCommitted'].includes(commit))?'attention':'normal',error:executionError};
  const complete=task.done===true && saved.complete===true;
  const saveFailed=saved.state==='failed' || Boolean(evidenceError);
  const collecting=saved.state==='collecting' || task.phase==='collecting';
  const evidence={
    label:saveFailed?t("ui.evidence.save.failed",{},"证据保存失败"):complete?download?t("ui.file.saved",{},"文件已保存"):upload?t("ui.upload.record.saved",{},"上传记录已保存"):t("ui.full.output.saved",{},"完整输出已保存"):task.phase==='finalizing'?t("ui.saving.final.result",{},"正在保存最终结果"):task.done?t("ui.evidence.incomplete",{},"证据不完整"):collecting?t("ui.saving.evidence",{},"正在保存证据"):t("ui.evidence.not.complete",{},"证据尚未完成"),
    tone:saveFailed?'error':task.done && !complete?'attention':'normal',error:evidenceError
  };
  const cleanup=cleanupError?{get label(){return t("ui.resource.cleanup.failed",{},"资源清理失败");},tone:'attention',error:cleanupError}:null;
  const accepted=native.launchAccepted===true || ['running','committing','completed'].includes(state) || native.remoteExitConfirmed===true || native.exitCode!=null;
  let remote=accepted?fileTask?t("ui.file.transfer.accepted",{},"文件传输已接纳"):t("ui.remote.execution.started",{},"远端执行已启动"):unknown?t("ui.remote.acceptance.unknown",{},"远端接纳结果未知"):native.launchQueued===true?t("ui.launch.queued.waiting.for.remote.confirmation",{},"启动请求已排队，等待远端确认"):native.execSent===true?t("ui.launch.requested.waiting.for.remote.confirmation",{},"已请求启动，等待远端确认"):t("ui.remote.acceptance.unconfirmed",{},"远端接纳待确认");
  if(state==='rejected')remote=t("ui.not.accepted.remotely",{},"远端未接纳");
  const steps=[
    {key:'recorded',get label(){return t("ui.request.recorded",{},"请求已记录");},state:'observed'},
    {key:'remote',label:remote,state:unknown?'unknown':state==='rejected'?'error':accepted?'observed':'current'},
    {key:'evidence',label:evidence.label+(evidenceError?'：'+brief(evidenceError):''),state:saveFailed?'error':task.done?complete?'observed':'unknown':collecting || task.phase==='finalizing'?'current':'unknown'}
  ];
  let durationLabel=t("ui.duration.not.provided",{},"用时未提供");
  if(Number.isFinite(task.createdAt) && Number.isFinite(task.finishedAt ?? now)){
    const seconds=Math.max(0,Math.floor(((task.finishedAt ?? now)-task.createdAt)/1000));
    durationLabel=t(task.done?'tasks.duration':'tasks.elapsed',{seconds},task.done?'用时 {seconds} 秒':'已持续 {seconds} 秒');
  }
  const inputText=upload && task.input?task.input.localPath+' → '+task.input.remotePath:task.input?.command ?? task.input?.remotePath ?? (task.inputPreview!=null?task.inputPreview+(task.inputTruncated?'…':''):task.requestId);
  let file=null;
  if(fileTask && task.input){
    const remotePath=task.file?.remotePath ?? task.input.remotePath ?? '';
    // SFTP paths use /; backslashes can be part of a remote filename.
    const name=remotePath.split('/').pop() || t("ui.remote.file",{},"远程文件");
    const delivered=download && complete && Boolean(task.file?.localPath),bytes=native.result?.size ?? (upload?native.received:null),sizeLabel=formatBytes(bytes),totalLabel=upload?formatBytes(native.total):null;
    file={name,remotePath,delivered,sizeLabel,exactBytes:sizeLabel!==null?bytes:null,
      pathLabel:upload?t("ui.local.source",{},"本地来源"):delivered?t("ui.saved.location",{},"保存位置"):t("ui.evidence.or.partial.file.location",{},"证据或残留位置"),
      localPath:upload?task.file?.localPath || task.input.localPath || t("ui.not.provided",{},"尚未提供"):delivered?task.file.localPath:task.evidence?.path || task.directory || t("ui.complete.file.not.delivered",{},"尚未交付完整文件"),
      summary:(delivered?t("ui.file.saved",{},"文件已保存"):execution.label+' · '+evidence.label)+(upload?' · '+(task.input.overwrite?t("ui.overwrite.allowed",{},"允许覆盖"):t("ui.overwrite.forbidden",{},"禁止覆盖")):'')+(sizeLabel?' · '+sizeLabel+(totalLabel?' / '+totalLabel:''):'')+' · '+durationLabel};
  }
  return {
    inputText,inputTruncated:!task.input && Boolean(task.inputTruncated),hasFullInput:Boolean(task.input),
    submittedAtLabel:time(task.createdAt),submittedAt:task.createdAt,durationLabel,
    execution,evidence,cleanup,steps,file,
    done:Boolean(task.done),download,upload,fileTask,kindLabel:upload?t("ui.upload.file",{},"上传文件"):download?t("ui.download.file",{},"下载文件"):t("ui.run.command",{},"执行命令"),
    canCancel:!task.done && task.phase!=='finalizing' && !task.cancelRequested,
    requestId:task.requestId,taskId:task.taskId,
    targetLabel:task.target?(task.target.name || task.target.endpoint)+' · '+task.target.endpoint+' · '+(task.target.username || t("ui.account.not.provided",{},"账号未提供")):t("ui.server.information.unavailable",{},"服务器信息不可用"),
    evidencePath:task.evidence?.path || task.directory || t("ui.not.provided",{},"尚未提供")
  };
}

