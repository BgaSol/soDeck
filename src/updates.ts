import type { Snapshot, Update } from "./core";
import type { ViewState } from "./views";
import { button as b, escape as e, icon } from "./ui";
import { date } from "./datetime";
import { renderReleaseNotes } from "./release-notes";
import { updateNetworkPanel } from "./update-network";
import { CORE_ID, updateWorking, updateItems } from "./update-model";

export function updateAction(id: string, u?: Update, blocked = false) {
  const attrs = `data-id="${e(id)}" id="update-action-${e(id)}" ${blocked ? "disabled" : ""}`;
  if (u?.phase === "error" || u?.phase === "incompatible") return b("retry-update", "重试", undefined, "quiet", attrs);
  if (!u || u.phase === "idle") return b("check-update", "检查更新", undefined, "text-button", attrs);
  if (u.phase === "unsupported") return b("usage-help", "查看更新方式", undefined, "quiet");
  return "";
}
export function updateStatus(u?: Update, paused = false) {
  const labels: Record<string, string> = { idle: "尚未检查", checking: "正在检查", waiting: paused ? "下载已暂停" : "等待下载", downloading: "正在下载", preparing: "正在校验和准备", current: "已是最新", available: paused ? "下载已暂停" : "等待自动下载", ready: "已准备好，重启后应用", error: u?.errorStage === "check" ? "暂时无法检查" : "更新未完成", incompatible: "新版不适用于当前环境", unsupported: "通过系统安装器更新", local: "手动管理" };
  return labels[u?.phase ?? "idle"] ?? "尚未检查";
}
export function updateNotes(id: string, u?: Update) {
  if (!u?.notes.trim()) return "";
  return `<details data-motion-details class="update-release-notes" data-persist="notes-${e(id)}"><summary id="update-notes-${e(id)}">更新说明</summary><div class="release-notes-markdown">${renderReleaseNotes(u.notes)}</div></details>`;
}
function updateRow(p: ReturnType<typeof updateItems>[number], v: ViewState) {
  const u = p.update, downloading = u?.phase === "downloading", busy = updateWorking(u);
  const progress = downloading ? `<div class="update-progress" data-dom-key="progress:${e(p.id)}"><progress aria-label="${e(p.name)}下载进度" ${u.totalBytes ? `value="${u.downloadedBytes}" max="${u.totalBytes}"` : ""}></progress><span>${(u.downloadedBytes / 1048576).toFixed(1)} MiB${u.totalBytes ? ` / ${(u.totalBytes / 1048576).toFixed(1)} MiB` : ""}</span></div>` : "";
  return `<article class="update-row" data-motion="item" data-update-id="${e(p.id)}" id="update-item-${e(p.id)}" tabindex="-1"><div class="maintenance-symbol">${icon(p.symbol)}</div><div class="update-content"><div class="maintenance-name"><b>${e(p.name)}</b><span>${p.kind}</span></div><p class="maintenance-meta">${e(p.version)}${u?.version && u.version !== p.version ? ` → <strong>${e(u.version)}</strong>` : ""} · <span class="update-state ${u?.phase === "error" || u?.phase === "incompatible" ? "update-error" : u?.readyVersion || u?.phase === "ready" || u?.phase === "current" ? "update-good" : ""}" role="status">${updateStatus(u, v.updateOverview.paused)}</span></p>${u?.readyVersion && u.readyVersion !== u.version ? `<p class="maintenance-meta">${e(u.readyVersion)} 已准备好，可先应用。</p>` : ""}${progress}${u?.network && busy ? `<p class="maintenance-meta update-route">${e(u.network.endpoint)}${u.network.attempt > 1 ? ` · 第 ${u.network.attempt} 个地址${downloading ? "，重新下载" : ""}` : ""}</p>` : ""}${u?.retryAt ? `<p class="maintenance-meta">将在 ${e(date(u.retryAt))} 自动重试一次。</p>` : ""}${u?.error ? `<details data-motion-details class="update-error-detail" data-persist="error-${e(p.id)}"><summary>查看原因</summary><p role="alert">${e(u.error)}</p></details>` : ""}${u?.phase === "local" ? '<p class="maintenance-meta">在插件详情中配置更新来源。</p>' : ""}${u?.phase === "unsupported" ? '<p class="maintenance-meta">SoDeck 由系统安装方式升级，插件仍会自动准备更新。</p>' : ""}</div><div class="update-row-actions">${!busy ? updateAction(p.id, u, v.updateOverview.busy || v.updateOverview.checking) : ""}${u?.phase === "local" ? b("locate-plugin", "配置来源", undefined, "text-button", `data-id="${e(p.id)}"`) : ""}</div>${updateNotes(p.id, u)}</article>`;
}
export function updatesPage(s: Snapshot, v: ViewState) {
  const all = updateItems(s, v), overview = v.updateOverview;
  const failed = all.filter(p => ["error", "incompatible"].includes(p.update?.phase ?? ""));
  const ready = all.filter(p => p.update?.readyVersion || p.update?.phase === "ready");
  const working = all.filter(p => updateWorking(p.update));
  const checkable = all.filter(p => !["local", "unsupported"].includes(p.update?.phase ?? ""));
  const busy = overview.checking || overview.busy || v.busy.has("updates");
  const queued = all.some(p => ["available", "waiting", "downloading", "preparing"].includes(p.update?.phase ?? ""));
  const summary = overview.checking ? "正在检查 SoDeck 和已安装插件…" : overview.error ? "更新需要处理" : overview.pausing ? "正在暂停下载…" : overview.paused ? `下载已暂停${ready.length ? `，${ready.length} 项已准备好` : ""}` : working.length ? `正在准备更新，${ready.length} 项已准备好` : failed.length ? `${ready.length} 项已准备好，${failed.length} 项需要处理` : ready.length ? `${ready.length} 项更新已准备好，方便时可重启应用` : checkable.length && checkable.every(p => p.update?.phase === "current") ? "已是最新版本" : "检查更新后会自动下载";
  return `<div class="section-heading maintenance-heading"><div><h2>软件更新</h2><p>自动准备 SoDeck 和已安装插件的更新，方便时再重启。</p></div><div class="actions">${b("check-all-updates", overview.checking ? "正在检查…" : "检查更新", "restart", "quiet", `id="check-all-updates" ${busy ? "disabled" : ""}`)}${overview.paused || overview.error ? b("continue-updates", "继续下载", "download", "primary", v.busy.has("update-control") ? "disabled" : "") : queued ? b("pause-updates", "暂停下载", undefined, "quiet", v.busy.has("update-control") ? "disabled" : "") : ""}${failed.length ? b("retry-update", "重试失败项", undefined, "quiet", busy ? "disabled" : "") : ""}</div></div><div class="update-summary"><p role="status">${summary}</p><span>${overview.lastCheckedAt ? `${overview.checkFailures ? "部分检查成功" : "最近检查"} ${e(date(overview.lastCheckedAt))}` : "尚未完成检查"}</span></div>${!overview.explanationSeen ? `<div class="update-summary"><p>发现更新后，现在会自动下载；重启仍由你决定。</p>${b("acknowledge-updates", "知道了", undefined, "text-button")}</div>` : '<p class="maintenance-meta">发现更新后会自动下载，由你决定何时重启。</p>'}${overview.error ? `<p class="error-box" role="alert">${e(overview.error)}</p>` : ""}${v.error ? `<p class="error-box" role="alert">${e(v.error)}</p>` : ""}<section class="update-group" aria-label="SoDeck 应用"><div class="maintenance-group-heading"><h3>SoDeck 应用</h3><span>当前版本 ${e(s.version)}</span></div>${updateRow(all[0], v)}</section><section class="update-group" aria-label="插件更新"><div class="maintenance-group-heading"><h3>已安装插件</h3><span>${s.plugins.length} 个</span></div>${all.slice(1).map(p=>updateRow(p, v)).join("") || '<p class="plugin-list-intro">安装插件后，可在这里查看更新进度。</p>'}</section><div class="maintenance-footer"><label class="automatic-updates"><input id="automatic-updates" type="checkbox" ${s.preferences.automaticUpdates !== false ? "checked" : ""}>每天自动检查并下载更新</label><span>${s.preferences.automaticUpdates !== false ? "每天在后台准备更新，不会自动重启。" : `仅在你点击检查更新后检查并下载。${overview.busy ? "本轮仍在继续，可暂停下载。" : ""}`}</span></div>${updateNetworkPanel(s, v)}`;
}
export function pendingUpdates(s: Snapshot, v: ViewState) {
  const pending = s.plugins.filter(p => p.pendingRestart);
  const core = v.updates[CORE_ID];
  const coreVersion = core?.readyVersion || (core?.phase === "ready" ? core.version : null);
  if (!pending.length && !coreVersion && !s.restartRequired) return "";
  const count = pending.length + (coreVersion ? 1 : 0);
  const blocked = v.busy.has("restart") || !!v.officialPreparation && v.officialPreparation.phase !== "finished";
  const targetApi = core?.readyApi;
  const incompatible = v.updateOverview.incompatiblePlugins ?? [];
  const restartLabel = core?.errorStage === "install" ? "重试安装并重启" : v.officialPreparation?.phase === "finished" && s.startedWithoutPlugins ? "重启并开始使用" : "重启并应用";
  return `<div class="maintenance-pending" data-motion="item" data-dom-key="restart-required" role="status"><div><b>${count ? `${count} 项变更等待重启` : "有变更等待重启"}</b><p>完成手头工作后，再统一重启应用。当前连接和任务会结束。</p>${coreVersion && (!targetApi || incompatible.length) ? `<p class="maintenance-meta">${!targetApi ? "此版本未提供目标 API 信息，部分插件可能需要在更新后继续升级。" : `${incompatible.map(p=>e(p)).join("、")} 需要在 SoDeck 更新后继续更新，期间可能暂时不可用。`}可能需要再次重启。</p>` : ""}<details data-motion-details data-persist="pending-updates"><summary>待应用清单</summary><ul>${coreVersion ? `<li>SoDeck → ${e(coreVersion)}</li>` : ""}${pending.map(p=>`<li>${e(p.manifest.name)}${p.pendingVersion ? ` → ${e(p.pendingVersion)}` : ""} · 重启后${p.enabled ? "启用" : "关闭"}</li>`).join("")}</ul></details></div>${b("restart-app", blocked ? "等待处理完成" : restartLabel, "restart", "primary", blocked ? "disabled" : "")}</div>`;
}
