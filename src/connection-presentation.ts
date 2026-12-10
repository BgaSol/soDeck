import {t} from './localization';
import type {Context} from './workspaces';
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

/** Combine snapshots by exact identity; a new attempt never changes the previous end's facts. */
export function connectionPresentation(view?:ConnectionView,workspace?:{context:Context;connected:boolean}) {
  const last=view?.lastDisconnection&&(!workspace||sameContext(view.lastDisconnection.context,workspace.context))?view.lastDisconnection:undefined;
  const updating=!!workspace&&!!view&&((view.context&&!sameContext(view.context,workspace.context))||(view.state==='connected'&&!workspace.connected)||(view.state!=='connected'&&view.state!=='connecting'&&workspace.connected));
  if(updating)return {label:t('connection.end.updating',{},'连接状态更新中'),last:undefined,attemptResult:'',canReconnect:false};
  if(view?.state==='connected'||(!view&&workspace?.connected))return {label:t('connections.connected',{},'已连接'),last:undefined,attemptResult:'',canReconnect:false};
  const node=view&&view.nodeCount>0?t('connections.hop',{value0:view.nodeIndex+1,value1:view.nodeCount},'第 {value0} / {value1} 站 · '):'';
  if(view?.state==='connecting')return {label:`${last?t('connection.end.reconnecting',{},'正在重新连接')+' · ':''}${node}${view.question?t('connections.awaiting.confirmation',{},'等待确认'):stageName(view.stage)}`,last,attemptResult:'',canReconnect:false};
  if(last){
    const attemptResult=view?.state==='failed'?t('connection.end.retryFailed',{message:view.error?.message??''},'本次重连失败：{message}'):view?.state==='cancelled'?t('connection.end.retryCancelled',{},'已取消重连'):'';
    return {label:`${t('connections.disconnected',{},'已断开')} · ${last.summary}`,last,attemptResult,canReconnect:true};
  }
  if(view?.state==='failed')return {label:view.error?t('connections.failed',{value0:node,value1:stageName(view.error.stage),value2:view.endpoint,value3:view.error.message},'{value0}{value1}失败 · {value2}：{value3}'):t('connections.connection.failed.please.retry',{},'连接失败，请重试'),last:undefined,attemptResult:'',canReconnect:true};
  return {label:view?.state==='cancelled'?t('connections.cancelled',{},'已取消'):t('connections.disconnected',{},'已断开'),last:undefined,attemptResult:'',canReconnect:true};
}
export function connectionSummary(view:ConnectionView) {
  const p=connectionPresentation(view);
  return p.attemptResult?`${p.label} · ${p.attemptResult}`:p.label;
}
