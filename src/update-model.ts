import type { Plugin, Snapshot, Update } from './core';
import { packageIcon } from './plugin-icons';
type UpdateState = { updates: Record<string, Update>; updateOverview?: {paused?:boolean;busy?:boolean;checking?:boolean} };

export const CORE_ID = "sodeck.core";
export const updateWorking = (u?: Update) => !!u && ["checking", "waiting", "downloading", "preparing"].includes(u.phase);
export const hasUpdate = (u?: Update) => !!u && (!!u.readyVersion || ["available", "waiting", "downloading", "preparing", "ready", "error", "incompatible"].includes(u.phase));
export function pluginUpdate(p: Plugin, v: UpdateState): Update {
  const u = v.updates[p.manifest.id];
  return u ?? { id: p.manifest.id, phase: p.manifest.updateSource ? "idle" : "local", version: null, notes: "", downloadedBytes: 0, totalBytes: null, error: null };
}
export function updateItems(s: Snapshot, v: UpdateState) {
  return [{ id: CORE_ID, name: "SoDeck", kind: "应用", version: s.version, target: s.target, symbol: "grid", update: v.updates[CORE_ID] }, ...s.plugins.map(p => ({ id: p.manifest.id, name: p.manifest.name, kind: "插件", version: p.manifest.version, target: p.manifest.target, symbol: packageIcon(p.manifest), update: pluginUpdate(p, v) }))];
}
export function updateNotice(s: Snapshot, v: UpdateState) {
  const items = updateItems(s,v);
  const count = items.filter(p=>hasUpdate(p.update)).length;
  const ready = s.restartRequired || !!v.updates[CORE_ID]?.readyVersion || v.updates[CORE_ID]?.phase === 'ready';
  const working = !!v.updateOverview?.busy || items.some(p=>updateWorking(p.update));
  const failed = items.some(p=>['error','incompatible'].includes(p.update?.phase??''));
  const label = ready ? '待重启' : v.updateOverview?.checking ? '检查更新中' : v.updateOverview?.paused ? '更新已暂停' : working ? '更新中' : failed ? '更新需处理' : count ? '有更新' : '';
  return {count,pending:!!label,label};
}
