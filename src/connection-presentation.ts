import {t} from './localization.ts';
import type {Context, Workspace} from './workspaces';
import type {ConnectionView} from './connections';

export interface DisconnectionSummary {
  eventId:string; context:Context; detectedAt:number; intentional:boolean; summary:string;
}
export function sameContext(a:Context|undefined|null,b:Context|undefined|null) {
  return !!a&&!!b&&a.workspaceId===b.workspaceId&&a.serverId===b.serverId&&a.connectionId===b.connectionId&&a.generation===b.generation;
}
const stages:Record<string,string>={preparing:'准备连接资料',credentials:'补充连接凭据',dns:'解析第一站地址',tcp:'访问第一站',sshHandshake:'SSH 握手与主机检查',authentication:'SSH 认证',privateKey:'读取私钥',sshTunnel:'建立 SSH 隧道',socks5:'通过 SOCKS5 访问下一站',connected:'已连接'};
const stageKeys:Record<string,string>={preparing:'connections.preparing.connection.details',credentials:'connections.waiting.for.credentials',dns:'connections.resolving.first.hop.address',tcp:'connections.connecting.to.first.hop',sshHandshake:'connections.ssh.handshake.and.host.verification',authentication:'connections.ssh.authentication',privateKey:'connections.reading.private.key',sshTunnel:'connections.opening.ssh.tunnel',socks5:'connections.connecting.to.next.hop.through.socks5',connected:'connections.connected'};
const stageName=(stage:string)=>t(stageKeys[stage]??stage,{},stages[stage]??stage);

export function canControlAttempt(view:ConnectionView, windowId:string) {
  return view.state==='connecting' && view.windowId===windowId;
}

export function questionStatus(question:NonNullable<ConnectionView['question']>) {
  switch(question.kind) {
    case 'credentials': return t('connections.prompt.credentials',{},'补充凭据');
    case 'targetChange': return t('connections.prompt.target',{},'确认重连目标');
    case 'hostKey': return question.previousFingerprint
      ? t('connections.prompt.verifyNew',{},'核对新指纹')
      : t('connections.prompt.verifyHost',{},'确认主机身份');
  }
}

export function connectionNodeIndex(view:ConnectionView) {
  const q=view.question;
  if(q?.kind==='targetChange')return view.nodeCount-1;
  return q?.nodeIndex??view.nodeIndex;
}

/** Combine snapshots by exact identity; a new attempt never changes the previous end's facts. */
export function connectionPresentation(view?:ConnectionView,workspace?:Pick<Workspace,'context'|'connected'|'windowId'>,windowId=workspace?.windowId) {
  const last=view?.lastDisconnection&&(!workspace||sameContext(view.lastDisconnection.context,workspace.context))?view.lastDisconnection:undefined;
  const updating=!!workspace&&!!view&&((view.context&&!sameContext(view.context,workspace.context))||(view.state==='connected'&&!workspace.connected)||(view.state!=='connected'&&view.state!=='connecting'&&workspace.connected));
  if(updating)return {label:t('connection.end.updating',{},'连接状态更新中'),last:undefined,attemptResult:'',canReconnect:false};
  if(view?.state==='connected'||(!view&&workspace?.connected))return {label:t('connections.connected',{},'已连接'),last:undefined,attemptResult:'',canReconnect:false};
  const node=view&&view.nodeCount>0&&view.question?.kind!=='targetChange'
    ? t('connections.hop',{value0:connectionNodeIndex(view)+1,value1:view.nodeCount},'第 {value0} / {value1} 站 · ') : '';
  if(view?.state==='connecting'){
    const q=view.question;
    const parts=[last?t('connection.end.reconnecting',{},'正在重新连接'):'',node+(q?questionStatus(q):stageName(view.stage))];
    if(q&&q.kind!=='targetChange'&&(q.nodeIndex<view.nodeCount-1||q.endpoint!==view.endpoint))parts.push(q.name,q.endpoint);
    if(q&&windowId&&!canControlAttempt(view,windowId))parts.push(view.windowId==='main'
      ? t('connections.prompt.inMain',{},'请在主窗口确认')
      : t('connections.prompt.inOther',{},'请在对应的工作区窗口确认'));
    return {label:parts.filter(Boolean).join(' · '),last,attemptResult:'',canReconnect:false};
  }
  if(last){
    const attemptResult=view?.state==='failed'?node+t('connection.end.retryFailed',{message:view.error?.message??''},'本次重连失败：{message}'):view?.state==='cancelled'?t('connection.end.retryCancelled',{},'已取消重连'):'';
    return {label:`${t('connections.disconnected',{},'已断开')} · ${last.summary}`,last,attemptResult,canReconnect:true};
  }
  if(view?.state==='failed'){
    const error=view.error;
    const label=!error?t('connections.connection.failed.please.retry',{},'连接失败，请重试')
      : view.nodeIndex===view.nodeCount-1
        ? t('connections.failed',{value0:node,value1:stageName(error.stage),value2:view.endpoint,value3:error.message},'{value0}{value1}失败 · {value2}：{value3}')
        : t('connections.failedAtHop',{value0:node,value1:stageName(error.stage),value2:error.message},'{value0}{value1}失败：{value2}');
    return {label,last:undefined,attemptResult:'',canReconnect:true};
  }
  return {label:view?.state==='cancelled'?t('connections.cancelled',{},'已取消'):t('connections.disconnected',{},'已断开'),last:undefined,attemptResult:'',canReconnect:true};
}
export function connectionSummary(view:ConnectionView, windowId?:string) {
  const p=connectionPresentation(view,undefined,windowId);
  return p.attemptResult?`${p.label} · ${p.attemptResult}`:p.label;
}
