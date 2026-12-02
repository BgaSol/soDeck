import {t,ht} from './localization.ts';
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
  return [{ id: CORE_ID, name: "SoDeck", kind: t("update.model.apply",{},"应用"), version: s.version, target: s.target, symbol: "grid", update: v.updates[CORE_ID] }, ...s.plugins.map(p => ({ id: p.manifest.id, name: p.manifest.name, kind: t("update.model.plugins",{},"插件"), version: p.manifest.version, target: p.manifest.target, symbol: packageIcon(p.manifest), update: pluginUpdate(p, v) }))];
}
export function updateNotice(s: Snapshot, v: UpdateState) {
  const items = updateItems(s,v);
  const count = items.filter(p=>hasUpdate(p.update)).length;
  const ready = s.restartRequired || !!v.updates[CORE_ID]?.readyVersion || v.updates[CORE_ID]?.phase === 'ready';
  const working = !!v.updateOverview?.busy || items.some(p=>updateWorking(p.update));
  const failed = items.some(p=>['error','incompatible'].includes(p.update?.phase??''));
  const label = ready ? t("update.model.restart.required",{},"待重启") : v.updateOverview?.checking ? t("update.model.checking.for.updates",{},"检查更新中") : v.updateOverview?.paused ? t("update.model.updates.paused",{},"更新已暂停") : working ? t("update.model.updating",{},"更新中") : failed ? t("update.model.updates.need.attention",{},"更新需处理") : count ? t("update.model.updates.available",{},"有更新") : '';
  return {count,pending:!!label,label};
}
