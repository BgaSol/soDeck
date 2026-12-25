import {t,ht,locale,subscribeLocale} from './localization.ts';
import {localizeDeclaration,type Catalogs} from '../packages/localization/index.js';
import {withLanguageUpdate} from './dom-update';
import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { loadFont, type FontValue, type FontPreset } from "./font-loader.js";
import { escape as e, button as b, icon } from "./ui";
import { updateDOM } from "./dom-update";
import {resourceIcon} from './plugin-icons';

export interface SettingsEntry { pluginId: string; pluginName: string; pageId: string; title: string; icon?: string; iconUrl?: string|null; order: number; enabled: boolean; available: boolean; error?: string }
interface Field { key: string; type: string; title: string; description: string; default: unknown; apply: string; min?: number; max?: number; step?: number; unit?: string; maxLength?: number; options: {value: unknown; title: string}[]; presets: FontPreset[]; visibleWhen?: {key: string; equals: unknown} }
export interface SettingsSnapshot { pluginId: string; pageId: string; definitionToken: string; revision: string; version: string; values: Record<string, unknown>; savedValues: Record<string, unknown>; warnings: string[]; application: string; declaration: {title: string; groups: {id: string; title: string; fields: Field[]}[]} }
interface Draft {applicationFailed?:boolean; snapshot: SettingsSnapshot; values: Record<string, unknown>; dirty: boolean; conflict: boolean; saving: boolean; message: string; error: string; fontErrors: Record<string, string>; fontPending: Set<string>; generation: number; request?: {input: unknown; values: string} }
interface ApplicationReport {pluginId:string;pageId:string;definitionToken:string;revision:string;target:string;surfaceId?:string;error?:string}
export interface SettingsSnapshot { sourceDeclaration?:SettingsSnapshot['declaration'];localizations?:Catalogs;applications?: ApplicationReport[] }
export interface SettingsEntry { version: string }
const copy = <T>(value: T): T => structuredClone(value);
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
export class ComponentSettings {
  entries: SettingsEntry[] = [];
  selected = "";
  private drafts = new Map<string, Draft>();
  private loading = new Map<string, Promise<void>>();
  private host?: HTMLElement;
  private active = "";
  private catalogPending?: Promise<void>;
  private catalogStale = true;
  private disposed = false;
  private catalogError = "";
  private applications = new Map<string, Map<string, string>>();
  private reports = new Map<string, ApplicationReport[]>();
  private stopLocale=subscribeLocale(()=>withLanguageUpdate(()=>{
    for(const d of this.drafts.values())if(d.snapshot.sourceDeclaration&&d.snapshot.localizations)d.snapshot.declaration=localizeDeclaration(d.snapshot.sourceDeclaration,d.snapshot.localizations,locale().language,d.snapshot.pageId);
    const draft=this.drafts.get(this.selected);if(draft&&this.host)this.paint(draft);this.render();
  }));
  constructor(private render: () => void, private catalogVisible=()=>true) {}
  closeDrafts() {return [...this.drafts].filter(([,d])=>d.dirty||d.saving).map(([id,d])=>({id:`settings:${id}`,title:d.snapshot.declaration.title,dirty:d.dirty,busy:d.saving}));}
  async closeInputs(decision:"collect"|"save"|"discard",operationId?:string) {
    if(decision!=="collect"&&[...this.drafts.values()].some(d=>d.saving))throw new Error(t("settings.settings.are.being.saved.wait.for.the.result",{},"设置正在保存，请等待原保存结果后返回处理"));
    if(decision==="save")for(const [key,d] of this.drafts)if(d.dirty){
      await this.save(key,true,operationId);
      if(d.dirty) {this.select(key);throw new Error(`${d.snapshot.declaration.title}：${d.error||d.message||t("settings.resolve.validation.errors.or.conflicts.on.the.settings",{},"请在设置页面处理校验或冲突")}`);}
    }
    if(decision==="discard")for(const d of this.drafts.values())if(d.dirty){d.values=copy(d.snapshot.values);d.dirty=false;d.request=undefined;d.generation++;d.error="";}
    return this.closeDrafts();
  }
  invalidateCatalog() { this.catalogStale=true; }
  catalog(force=true): Promise<void> {
    if(force||this.catalogError&&!this.catalogPending)this.invalidateCatalog();
    if(this.catalogPending)return this.catalogPending;
    if(!this.catalogStale||this.disposed)return Promise.resolve();
    this.catalogStale=false;
    return this.catalogPending=this.readCatalog().finally(()=>{
      this.catalogPending=undefined;
      if(this.catalogStale && !this.disposed && this.catalogVisible())return this.catalog(false);
    });
  }
  private async readCatalog() {
    try {
      const entries = await invoke<SettingsEntry[]>("settings_catalog");
      if (this.disposed || this.catalogStale) return;
      const recovered=!!this.catalogError;
      this.catalogError="";
      if (recovered || !same(entries, this.entries)) {
        const previous=this.entries;this.entries=entries;this.active="";this.render();
        for(const entry of entries){const key=`${entry.pluginId}/${entry.pageId}`;if(entry.available&&this.drafts.has(key)&&previous.find(p=>`${p.pluginId}/${p.pageId}`===key)?.version!==entry.version)void this.read(key);}
      }
    }
    catch (error) { if(!this.disposed){this.catalogError = String(error);this.render();} }
  }
  navigation(active = true) {
    const retry=this.catalogError ? `<li>${b("retry-catalog",t("console.read.again",{},"重新读取"),undefined,"console-settings-item",`title="${e(this.catalogError)}"`)}</li>` : "";
    return retry+this.entries.map(p => {
      const key = `${p.pluginId}/${p.pageId}`, draft = this.drafts.get(key);
      return `<li>${b("component-settings", `<span>${e(p.title)}</span>${draft?.dirty ? ` <span class="settings-draft-dot" title="${ht("settings.unsaved",{},"未保存")}">●</span>` : ""}`, resourceIcon(p.iconUrl,p.icon || "settings"), "console-settings-item", `id="component-nav-${e(key)}" data-id="${e(key)}" title="${e(p.title)}" aria-current="${active && this.selected === key ? "page" : "false"}"`)}</li>`;
    }).join("");
  }
  select(key: string) { this.selected = key; this.active = ""; this.render(); }
  mount(host: HTMLElement | null, visible: boolean) {
    this.host = visible ? host ?? undefined : undefined;
    if (!this.host) { this.active = ""; return; }
    if (this.active === this.selected && this.host.dataset.settingsKey === this.selected) return;
    this.active = this.selected;
    this.host.dataset.settingsKey = this.selected;
    const entry = this.entries.find(p => `${p.pluginId}/${p.pageId}` === this.selected);
    if (!entry?.available) { updateDOM(this.host, `<div class="section-heading"><div><h2>${e(entry?.title ?? t("settings.component.settings",{},"组件设置"))}</h2><p>${e(entry?.error ?? this.catalogError ?? t("settings.select.a.component",{},"请选择组件"))}</p></div></div>`); return; }
    const draft = this.drafts.get(this.selected);
    if (draft) this.paint(draft);
    else { this.host.innerHTML = `<p class="hint" role="status">${ht("settings.reading.settings",{},"正在读取设置…")}</p>`; void this.read(this.selected); }
  }
  private async read(key: string, reload = false) {
    if (this.loading.has(key)) return this.loading.get(key);
    const entry = this.entries.find(p => `${p.pluginId}/${p.pageId}` === key); if (!entry?.available) return;
    const job = (async () => {
      try {
        const snapshot = await invoke<SettingsSnapshot>("settings_page", {pluginId: entry.pluginId, pageId: entry.pageId});
        if (this.disposed || !this.entries.some(p => p.available && p.pluginId === entry.pluginId && p.pageId === entry.pageId && p.version === entry.version)) return;
        if(snapshot.sourceDeclaration&&snapshot.localizations)snapshot.declaration=localizeDeclaration(snapshot.sourceDeclaration,snapshot.localizations,locale().language,snapshot.pageId);
        const old = this.drafts.get(key);
        if (!old || reload || !old.dirty) this.drafts.set(key, {snapshot, values: copy(snapshot.values), dirty: false, conflict: false, saving: false, message: "", error: "", fontErrors: {}, fontPending: new Set(), generation: (old?.generation ?? 0) + 1});
        else if (old.snapshot.revision !== snapshot.revision || old.snapshot.definitionToken !== snapshot.definitionToken) old.conflict = true;
        if (this.selected === key && this.host) {
          if(old?.dirty && !reload)this.feedback(old);else this.paint(this.drafts.get(key)!);
        }
        for(const report of snapshot.applications ?? [])this.applied(report);
      } catch (error) {
        if (this.disposed) return;
        const draft = this.drafts.get(key);
        if (draft) { draft.error = t("settings.could.not.read.settings.your.current.content.is",{value0:(error)},"读取设置失败，已保留当前内容：{value0}"); this.feedback(draft); }
        else if (this.selected === key && this.host) updateDOM(this.host, `<p class="error-box" role="alert">${e(error)}</p>${b("reload-component-settings",t("settings.read.again",{},"重新读取"),undefined,"quiet")}`);
      }
      finally {
        this.loading.delete(key);
        if (!this.disposed && this.entries.some(p => p.available && p.pluginId === entry.pluginId && p.pageId === entry.pageId && p.version !== entry.version)) void this.read(key);
      }
    })(); this.loading.set(key, job); return job;
  }
  private field(f: Field, d: Draft) {
    const value = d.values[f.key], id = `setting-${f.key}`, disabled = d.saving ? "disabled" : "";
    const attrs = `id="${id}" data-setting="${e(f.key)}" ${disabled}`;
    let control: string;
    if (f.type === "boolean") control = `<label class="setting-switch"><input ${attrs} type="checkbox" role="switch" ${value ? "checked" : ""}><span aria-hidden="true"></span></label>`;
    else if (f.type === "number") control = `<div class="setting-number"><input ${attrs} type="number" value="${e(value)}" min="${f.min}" max="${f.max}" step="${f.step}"><span>${e(f.unit)}</span></div>`;
    else if (f.type === "select") control = `<select ${attrs}>${f.options.map((c,i) => `<option value="${i}" ${same(c.value,value) ? "selected" : ""}>${e(c.title)}</option>`).join("")}</select>`;
    else if (f.type === "font") {
      const font = value as FontValue;
      control = `<div class="setting-font"><select ${attrs}>${f.presets.map(p => `<option value="${e(p.id)}" ${font.source === "preset" && font.id === p.id ? "selected" : ""}>${e(p.title)}</option>`).join("")}<option value="local" ${font.source === "local" ? "selected" : ""}>${ht("settings.local.font",{},"本机字体")}</option></select><input data-local-font="${e(f.key)}" aria-label="${ht("settings.local.font.name",{},"本机字体名称")}" placeholder="${ht("settings.for.example.cascadia.code",{},"例如 Cascadia Code")}" maxlength="128" value="${e(font.family)}" ${font.source === "local" ? "" : "hidden"} ${disabled}><p class="setting-font-sample" data-font-sample="${e(f.key)}">${ht("settings.aa.0o.1il",{},"Aa 0O 1Il → ┌─┐ 中文")}</p><small data-font-status="${e(f.key)}" role="status"></small></div>`;
    } else control = `<input ${attrs} value="${e(value)}" maxlength="${f.maxLength ?? 1024}">`;
    return `<div class="setting-row" data-setting-row="${e(f.key)}" data-setting-type="${e(f.type)}" ${f.visibleWhen && !same(d.values[f.visibleWhen.key], f.visibleWhen.equals) ? "hidden" : ""}><div><label for="${id}">${e(f.title)}</label>${f.description ? `<p>${e(f.description)}</p>` : ""}</div>${control}</div>`;
  }
  private paint(d: Draft, focusId?: string) {
    const host = this.host; if (!host) return;
    const focused = focusId ?? (host.contains(document.activeElement) ? (document.activeElement as HTMLElement).id : "");
    const entry = this.entries.find(p => `${p.pluginId}/${p.pageId}` === this.selected);
    updateDOM(host, `<div class="section-heading"><div><div class="settings-title"><h2>${e(d.snapshot.declaration.title)}</h2><span class="hint">${e(d.snapshot.version)}</span></div><p>${ht("settings.applies.to.all.servers.and.windows",{value2:(entry?.enabled ? "" : t("settings.configurable.while.the.plugin.is.disabled",{}," · 插件关闭时也可配置"))},"适用于所有服务器与窗口{value2}")}</p></div></div><form class="component-settings-form"><div class="settings-fields">${d.snapshot.declaration.groups.map(g => `<fieldset data-dom-key="group:${e(g.id)}"><legend>${e(g.title)}</legend>${g.fields.map(f => this.field(f,d)).join("")}</fieldset>`).join("")}<div class="settings-warnings">${d.snapshot.warnings.map(w => `<p>${e(w)}</p>`).join("")}</div></div><footer class="settings-commit"><div class="settings-feedback" id="settings-feedback" role="status" tabindex="-1"></div><div class="settings-save-bar">${b("save-component-settings",t("settings.save",{},"保存"),undefined,"primary",'id="settings-save"')}${b("discard-component-settings",t("settings.discard.changes",{},"放弃更改"),undefined,"quiet",'id="settings-discard"')}${b("defaults-component-settings",t("settings.restore.defaults",{},"恢复默认"),undefined,"text-button",'id="settings-defaults"')}</div></footer></form>`);
    host.oninput = event => this.input(event, d);
    host.onchange = event => this.input(event, d);
    host.querySelector("form")!.onsubmit = event => {event.preventDefault(); void this.save();};
    d.snapshot.declaration.groups.flatMap(g => g.fields).filter(f => f.type === "font").forEach(f => void this.preview(f,d));
    this.feedback(d);
    if (focused) {
      const target = host.querySelector<HTMLElement>(`#${CSS.escape(focused)}`);
      (target && !target.matches(":disabled") ? target : host.querySelector<HTMLElement>(".settings-feedback"))?.focus({preventScroll:true});
    }
  }
  private input(event: Event, d: Draft) {
    const input = event.target as HTMLInputElement | HTMLSelectElement;
    const key = input.dataset.setting ?? input.dataset.localFont; if (!key || d.saving) return;
    const field = d.snapshot.declaration.groups.flatMap(g => g.fields).find(f => f.key === key)!;
    if (input.dataset.localFont) d.values[key] = {source: "local", family: input.value};
    else if (field.type === "boolean") d.values[key] = (input as HTMLInputElement).checked;
    else if (field.type === "number") d.values[key] = input.value === "" ? null : Number(input.value);
    else if (field.type === "select") d.values[key] = field.options[Number(input.value)].value;
    else if (field.type === "font") d.values[key] = input.value === "local" ? {source: "local", family: ""} : {source: "preset", id: input.value};
    else d.values[key] = input.value;
    d.dirty = !same(d.values,d.snapshot.values); d.message = ""; d.error = ""; d.request = undefined;
    if (field.type === "font") {
      const local = this.host?.querySelector<HTMLInputElement>(`[data-local-font="${CSS.escape(key)}"]`); if (local) {local.hidden = (d.values[key] as FontValue).source !== "local"; if (!input.dataset.localFont) local.value = "";}
      void this.preview(field,d);
    }
    this.previewMetrics(d);
    for (const f of d.snapshot.declaration.groups.flatMap(g => g.fields)) if (f.visibleWhen) this.host?.querySelector<HTMLElement>(`[data-setting-row="${CSS.escape(f.key)}"]`)?.toggleAttribute("hidden", !same(d.values[f.visibleWhen.key],f.visibleWhen.equals));
    this.feedback(d); this.render();
  }
  private async preview(f: Field, d: Draft) {
    this.previewMetrics(d);
    const value = copy(d.values[f.key] as FontValue), generation = d.generation;
    const valid = () => !this.disposed && this.drafts.get(`${d.snapshot.pluginId}/${d.snapshot.pageId}`) === d && d.generation === generation && same(d.values[f.key],value);
    d.fontPending.add(f.key); delete d.fontErrors[f.key]; this.feedback(d);
    if(this.drafts.get(this.selected)===d){const status=this.host?.querySelector(`[data-font-status="${CSS.escape(f.key)}"]`);if(status)status.textContent=t("settings.loading.font",{},"正在加载字体…");}
    try {
      const base = new URL(`${d.snapshot.pluginId}/settings/${d.snapshot.definitionToken}/`,convertFileSrc("","sodeck-plugin"));
      const family = await loadFont(value,f.presets,path => new URL(path,base).href);
      if (!valid()) return;
      const sample = this.host?.querySelector<HTMLElement>(`[data-font-sample="${CSS.escape(f.key)}"]`); if (this.drafts.get(this.selected) === d && sample) sample.style.fontFamily = family;
    } catch (error) { if (valid()) d.fontErrors[f.key] = String(error); }
    finally { if (valid()) {d.fontPending.delete(f.key); if (this.drafts.get(this.selected) === d) {const status = this.host?.querySelector(`[data-font-status="${CSS.escape(f.key)}"]`); if (status) status.textContent = d.fontErrors[f.key] ?? t("settings.font.loaded.bundled.fonts.are.available.offline",{},"字体已加载 · 预置字体离线可用"); this.feedback(d);} } }
  }
  private previewMetrics(d: Draft) {
    if (this.drafts.get(this.selected) !== d || !((d.snapshot.pluginId === "sodeck.terminal" && d.snapshot.pageId === "appearance") || (d.snapshot.pluginId === "sodeck.files" && d.snapshot.pageId === "editor"))) return;
    for (const key of ["fontSize", "lineHeight"]) {
      const field = d.snapshot.declaration.groups.flatMap(g => g.fields).find(f => f.key === key);
      if (!field) continue;
      const value = d.values[key];
      const valid = typeof value === "number" && Number.isFinite(value) && value >= field.min! && value <= field.max!;
      for (const sample of this.host?.querySelectorAll<HTMLElement>("[data-font-sample]") ?? []) sample.style[key as "fontSize" | "lineHeight"] = valid ? `${value}${key === "fontSize" ? "px" : ""}` : "";
    }
  }
  private feedback(d: Draft) {
    if (!this.host || this.drafts.get(this.selected) !== d) return;
    const node = this.host.querySelector<HTMLElement>(".settings-feedback"); if (!node) return;
    node.classList.toggle("error-box",Boolean(d.error));
    const text = d.conflict ? t("settings.settings.changed.in.another.window.or.plugin.version",{value0:(b("reload-component-settings",t("settings.load.latest.values",{},"载入最新值"),undefined,"text-button",'id="settings-reload"'))},"其他窗口或插件版本已更新，草稿已保留。{value0}") : e(d.error || d.message || (d.dirty ? t("settings.unsaved.changes",{},"有未保存的更改") : d.snapshot.application === "newInstance" ? t("settings.applies.to.rules.created.later",{},"用于之后新建的规则") : t("settings.applies.to.components.after.saving",{},"保存后应用于组件")));
    updateDOM(node,text+(d.applicationFailed ? b("retry-component-settings",t("settings.retry.applying",{},"重试应用"),undefined,"text-button",'id="settings-retry"') : ""));
    for(const input of this.host.querySelectorAll<HTMLInputElement|HTMLSelectElement>("input,select"))input.disabled=d.saving;
    const save = this.host.querySelector<HTMLButtonElement>('[data-action="save-component-settings"]')!;
    save.disabled = d.saving || !d.dirty || d.conflict || d.fontPending.size > 0 || Object.keys(d.fontErrors).some(key => !same(d.values[key],d.snapshot.values[key]));
    save.textContent = d.saving ? t("settings.saving",{},"保存中…") : t("settings.save",{},"保存");
  }
  async action(action: string) {
    const d = this.drafts.get(this.selected);
    if (action === "reload-component-settings") {await this.read(this.selected,true); this.render(); return;}
    if (!d || d.saving) return;
    if (action === "save-component-settings") {await this.save(); return;}
    if (action === "retry-component-settings") {await invoke("retry_settings_apply",{pluginId:d.snapshot.pluginId,pageId:d.snapshot.pageId,revision:d.snapshot.revision}); d.message=t("settings.settings.saved.retrying",{},"设置已保存，正在重试应用…");this.feedback(d);return;}
    if (action === "defaults-component-settings" || action === "discard-component-settings") {
      d.values = action === "defaults-component-settings" ? Object.fromEntries(d.snapshot.declaration.groups.flatMap(g => g.fields).map(f => [f.key,copy(f.default)])) : copy(d.snapshot.values);
      d.dirty=!same(d.values,d.snapshot.values);d.generation++;d.fontErrors={};d.fontPending.clear();d.error="";d.message="";d.request=undefined;this.paint(d);this.render();
    }
  }
  private async save(key=this.selected,closing=false,operationId?:string) {
    const d=this.drafts.get(key);if(!d||d.saving||d.conflict||d.fontPending.size>0||Object.keys(d.fontErrors).some(k=>!same(d.values[k],d.snapshot.values[k]))||(!closing&&!this.host?.querySelector<HTMLFormElement>("form")?.reportValidity()))return;
    const focusId=this.host?.contains(document.activeElement)?(document.activeElement as HTMLElement).id:"";
    const values=JSON.stringify(d.values);
    d.request ??= {values,input:{definitionToken:d.snapshot.definitionToken,baseRevision:d.snapshot.revision,requestId:crypto.randomUUID(),values:copy(d.values)}};
    d.saving=true;d.error="";this.feedback(d);
    try {
      const result=await invoke<{persisted:boolean;conflict?:boolean;snapshot:SettingsSnapshot}>("save_settings",{pluginId:d.snapshot.pluginId,pageId:d.snapshot.pageId,input:{...(d.request.input as Record<string,unknown>),...(operationId?{closeOperationId:operationId}:{})}});
      if(result.conflict){d.conflict=true;d.message=t("settings.save.conflict.your.draft.is.preserved",{},"保存冲突，草稿已保留");return;}
      d.snapshot=result.snapshot;d.values=copy(result.snapshot.values);d.dirty=false;d.request=undefined;d.message=result.snapshot.application==="newInstance"?t("settings.saved.for.new.rules",{},"已保存，用于新建规则"):result.snapshot.application==="nextInstance"?t("settings.saved.applies.when.the.component.starts",{},"已保存，组件启动后使用"):t("settings.settings.saved.applying",{},"设置已保存，正在应用…");
    }catch(error){d.error=String(error);}
    finally{d.saving=false;if(this.selected===key&&this.host)this.paint(d,focusId);for(const report of this.reports.get(key)??[])this.applied(report);this.render();}
  }
  changed(snapshot: SettingsSnapshot) {
    const key=`${snapshot.pluginId}/${snapshot.pageId}`, d=this.drafts.get(key);if(!d||d.saving)return;
    if(d.snapshot.definitionToken===snapshot.definitionToken&&BigInt(d.snapshot.revision)>=BigInt(snapshot.revision))return;
    void this.read(key);
  }
  applied(report: ApplicationReport) {
    const key=`${report.pluginId}/${report.pageId}`,d=this.drafts.get(key);
    const reports=this.reports.get(key)??[];
    if(!reports.includes(report)){reports.push(report);while(reports.length>64)reports.shift();this.reports.set(key,reports);}
    if(!d||d.snapshot.revision!==report.revision||d.snapshot.definitionToken!==report.definitionToken)return;
    const applicationKey=`${key}/${report.definitionToken}/${report.revision}`;
    let targets=this.applications.get(applicationKey);if(!targets){targets=new Map();this.applications.set(applicationKey,targets);while(this.applications.size>64)this.applications.delete(this.applications.keys().next().value!);}targets.set(report.surfaceId??report.target,report.error??"");
    const errors=[...targets.values()].filter(Boolean);
    d.applicationFailed=errors.length>0;
    if(errors.length){d.error=t("settings.settings.saved.some.components.could.not.apply.them",{value0:(errors.join("；"))},"设置已保存，部分组件未应用：{value0}");if(this.selected===key)this.feedback(d);}
    else{d.error="";d.message=d.snapshot.application==="newInstance"?t("settings.saved.for.new.rules",{},"已保存，用于新建规则"):[...targets.keys()].some(t=>t!=="backend")?t("settings.saved.component.display.updated",{},"已保存，组件显示已更新"): t("settings.settings.saved.waiting.for.visible.components.to.apply",{},"设置已保存，等待可见组件应用");if(this.selected===key)this.feedback(d);}
  }
  dispose() {this.stopLocale(); this.disposed = true; this.mount(null, false); for (const d of this.drafts.values()) d.generation++; }
}
