import {t} from './localization.js';
export const address = value => value?.host && value.port ? `${value.host.includes(':') ? '[' + value.host + ']' : value.host}:${value.port}` : '';
export const active = run => !!run && (!run.canStart || !!run.queryError);
const loopback = host => host === '::1' || /^127\./.test(host || '');
const targetEqual = (a,b) => !!a && !!b && a.host === b.host && a.port === b.port;
// The publisher uses wall-clock milliseconds. Future observations can become
// usable later, whereas an expired observation has no remaining deadline.
export function freshness(observedAt, now) {
  if (!Number.isSafeInteger(observedAt) || observedAt < 0) return {current:false, next:Infinity};
  if (observedAt > now) return {current:false, next:observedAt};
  const end = observedAt + 15000;
  return now < end ? {current:true, next:end} : {current:false, next:Infinity};
}
export function runtimeMatches(row) {
  const a=row.rule,b=row.run?.rule;
  return !b || a.type===b.type && a.bind?.host===b.bind?.host && a.bind?.port===b.bind?.port && targetEqual(a.target,b.target);
}
export function candidates(records,targets) {
  const matches = target => targets.some(t=>targetEqual(target,t));
  const relevant=records.filter(row=>row.rule?.type==='tcpForward' && (matches(row.rule.target)&&loopback(row.rule.bind?.host) || active(row.run)&&matches(row.run.rule?.target)&&loopback(row.run.rule?.bind?.host)));
  const blocked=relevant.filter(row=>active(row.run) && (row.run.ownedElsewhere||row.run.queryError||row.run.stopRequested||!runtimeMatches(row)||!['starting','running'].includes(row.run.snapshot?.state)));
  const usable=relevant.filter(row=>!blocked.includes(row));
  const running=usable.filter(row=>active(row.run)&&row.run.snapshot?.state==='running');
  const starting=usable.filter(row=>active(row.run)&&row.run.snapshot?.state==='starting');
  const rows=running.length?running:starting.length?starting:usable.filter(row=>!active(row.run));
  const block=blocked[0];
  const reason=!block?'':block.run.ownedElsewhere?t('ui.rule.is.running.in.another.connection.context',{},'规则正在其他连接上下文运行'):block.run.queryError?t('ui.tunnel.state.unconfirmed',{},'隧道状态待确认'):!runtimeMatches(block)?t('ui.configuration.changed.review.it.in.network.tunnels',{},'配置已修改，请在网络隧道中处理'):t('ui.previous.listener.cleanup.is.unconfirmed',{},'原监听尚未确认清理');
  return {rows,all:usable,blocked:block,reason};
}
export function present(row,records,selectedId,ready,now=Date.now()) {
  const match=candidates(records,row.targets||[]);
  const selected=selectedId?match.all.find(item=>item.rule.id===selectedId):(match.rows.length===1?match.rows[0]:null);
  const selectionLost=!!selectedId&&!selected;
  const choices=selected&&!match.rows.includes(selected)?match.all:match.rows;
  const run=selected?.run;
  const running=run?.snapshot?.state==='running'&&!run.queryError&&!run.stopRequested&&!run.ownedElsewhere&&runtimeMatches(selected);
  const {current,next}=freshness(running ? run.observedAt : null,now);
  const entry=current?address(run.snapshot.address):'';
  return {match,selected,selectionLost,choices,run,running,current,next,entry,canCopy:ready&&!!entry};
}
