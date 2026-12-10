import {connectionPresentation} from "./connection-presentation";
import {ht,t as tr,subscribeLocale,acceptLocale} from './localization.ts';
import { core, type Snapshot, type UpdateSnapshot } from './core';
import { button as b, escape as e, icon } from './ui';
import { tabControls } from './tab-strip';
import type { Workspaces, Projection, Context } from './workspaces';
import type { ConnectionsUi } from './connections';
import { enterMotion } from './motion.js';
import { applyTheme } from './theme';
import {withLanguageUpdate} from './dom-update';
import { updateDOM } from './dom-update';
import { WeatherAmbience } from './weather-ambience';

export const consolePages = [
  ['connections', '服务器连接', 'server'], ['plugins', '插件', 'plug'],
  ['messages', '消息', 'bell'], ['logs', '日志', 'log'], ['status', '状态', 'info'],
  ['settings', '设置', 'settings'], ['updates', '更新', 'download'],
] as const;
export type ConsolePage = typeof consolePages[number][0];
export type ShellRoute = {kind:'console';page:ConsolePage} | {kind:'workbench'};

/** Owns navigation and application reads; component surfaces belong to Workspaces. */
export class Shell {
  route: ShellRoute;
  snapshot?: Snapshot;
  error = '';
  networkStale = true;
  onRead?: (updates?: UpdateSnapshot) => void;
  private reads = new Map<string, {busy: boolean; dirty: boolean; completion?: Promise<void>}>();
  private readErrors = new Map<string, string>();
  private network?: Snapshot['network'];
  private projection?: Projection;
  private revision = 0;
  private windowVisible = true;
  private startupApplied = false;
  private disposed = false;
  private localeUnsubscribe:()=>void;
  private workspaces?: Workspaces;
  private connections?: ConnectionsUi;
  private consolePage: ConsolePage = 'connections';
  onPage?: (page: ConsolePage) => void;
  onConsoleVisibility?: (page: ConsolePage | null) => void;
  onNavigationChanged?:()=>void;
  readonly catalog: HTMLElement;
  readonly content: HTMLElement;
  readonly tabs: HTMLElement;
  readonly pickerButton: HTMLButtonElement;
  readonly page: HTMLElement;
  private readonly settingsNavigation: HTMLElement;
  private readonly weather: WeatherAmbience;
  constructor(readonly root: HTMLElement, private main: boolean) {
    this.route = main ? {kind:'console',page:'connections'} : {kind:'workbench'};
    root.innerHTML = `<header class="topbar" data-tauri-drag-region="deep"><button id="catalog-tab" aria-label="${ht("shell.sodeck.console",{},"SoDeck 管理台")}" aria-selected="true">${icon('grid')}<span>SoDeck</span></button><div class="tab-navigation"><div class="server-tabs" id="server-tabs" role="tablist" aria-label="${ht("shell.server.workspaces",{},"服务器工作区")}"></div>${tabControls(tr('shell.tabs',{},'服务器标签'),'shell.tabs')}</div><button id="new-workspace" class="sd-icon" aria-label="${main ? tr("shell.connect.to.server",{},"连接服务器") : tr("shell.choose.server",{},"选择服务器")}" title="${main ? tr("shell.connect.to.server",{},"连接服务器") : tr("shell.choose.server",{},"选择服务器")}" ${main ? '' : 'aria-haspopup="dialog" aria-expanded="false"'}>${icon('plus')}</button><div id="drag-region" class="drag-region" aria-hidden="true"></div><nav class="global-tools" aria-label="${ht("shell.application.tools",{},"应用工具")}">${b('updates','<span id="update-notice-label"></span>','download','icon-label','id="updates-button" hidden')}${b('messages',`<span id="message-count">${ht("shell.messages",{},"消息")}</span>`,'bell','icon-label','id="messages-button"')}${b('settings',tr("shell.settings",{},"设置"),'settings','icon-label','id="settings-button"')}</nav><div id="window-controls" class="window-controls">${b('minimize','','minus','',`aria-label="${ht("shell.minimize",{},"最小化")}"`)}${b('maximize','','maximize','',`id="maximize-button" aria-label="${ht("shell.maximize.or.restore",{},"最大化或还原")}"`)}${b('close-window','','close','close-window',`aria-label="${ht("shell.close.window",{},"关闭窗口")}"`)}</div></header><main class="workspace" id="server-workspace"><section id="management-console" class="management-console"><nav class="console-nav" aria-label="${ht("shell.console.2",{},"管理台")}">${consolePages.map(([id,label,symbol])=>`<button data-console-page="${id}" title="${e(tr('shell.'+id,{},label))}" ${id === 'settings' ? 'aria-controls="console-settings-nav" aria-expanded="false"' : ''}>${icon(symbol)}<span>${e(tr('shell.'+id,{},label))}</span>${id === 'updates' ? '<span id="console-update-count" class="console-nav-badge" hidden></span>' : id === 'messages' ? '<span id="console-message-count" class="console-nav-badge" hidden></span>' : ''}</button>${id === 'settings' ? `<ul id="console-settings-nav" class="console-settings-nav" aria-label="${ht("shell.settings.categories",{},"设置分类")}" hidden></ul>` : ''}`).join('')}<button id="return-workbench" class="sd-quiet" hidden>${icon('chevron-left')}<span>${ht("shell.back.to.workbench",{},"返回工作台")}</span></button></nav><div class="console-main"><div id="server-catalog"></div><section id="console-page" class="console-page" hidden><p id="layer-error" role="status" class="error-box" hidden></p><div id="layer-content" class="layer-content"></div></section></div></section><div id="workspace-content" hidden></div></main><footer id="shell-status" class="shell-status sd-edge-top"></footer><div id="toasts" class="toasts" aria-live="polite"></div>`;
    this.catalog=root.querySelector('#server-catalog')!;
    this.content=root.querySelector('#workspace-content')!;
    this.tabs=root.querySelector('#server-tabs')!;
    this.pickerButton=root.querySelector('#new-workspace')!;
    this.page=root.querySelector('#console-page')!;
    this.settingsNavigation=root.querySelector('#console-settings-nav')!;
    this.weather=new WeatherAmbience(root);
    root.querySelector('#catalog-tab')!.addEventListener('click',()=>this.showConsole());
    root.querySelector('#return-workbench')!.addEventListener('click',()=>this.showWorkbench());
    root.querySelector('.console-nav')!.addEventListener('click',event=>{
      const id=(event.target as Element).closest<HTMLElement>('[data-console-page]')?.dataset.consolePage;
      if(id)this.navigate(id as ConsolePage);
    });
    if(main)this.pickerButton.addEventListener('click',()=>this.navigate('connections'));
    this.refreshLanguage();
    this.localeUnsubscribe=subscribeLocale(()=>withLanguageUpdate(()=>{this.refreshLanguage();this.onRead?.();}));
    this.paint();
  }
  attach(workspaces: Workspaces, connections: ConnectionsUi) {
    this.workspaces=workspaces;this.connections=connections;
    this.syncVisibility();
    workspaces.setHostCallbacks(state=>{this.projection=state;if(this.route.kind==='workbench'&&!state.window.activeWorkspace&&this.main)this.navigate('connections');else this.paint();},()=>this.showWorkbench(),blocked=>this.setBlocked(blocked),()=>this.selectionChanged());
    connections.setNavigation({begin:()=>++this.revision,accept:async(context,revision)=>{
      if(revision!==this.revision||this.disposed)return;
      await coreFocus(context);
      await workspaces.refresh();
      if(revision===this.revision&&!this.disposed)this.showWorkbench();
    }});
    this.paint();
  }
  navigate(page:ConsolePage) {
    if(!this.main)return;
    const changed=this.route.kind!=='console'||this.route.page!==page;
    this.revision++;this.consolePage=page;this.route={kind:'console',page};this.paint();this.onPage?.(page);this.syncVisibility();
    if(changed)enterMotion(page==='connections'?this.catalog:this.page,'x');
  }
  selectionChanged(){this.revision++;}
  showConsole(){this.navigate(this.consolePage);}
  get navigationVisible(){return this.windowVisible&&!this.disposed;}
  setWindowVisible(visible:boolean) {
    if(this.windowVisible===visible)return;
    if(!visible)this.revision++;
    this.windowVisible=visible;this.syncVisibility();
  }
  get navigationRevision() { return this.revision; }
  get visibleConsolePage(): ConsolePage | null { return this.windowVisible && this.route.kind === 'console' ? this.route.page : null; }
  private syncVisibility(){this.weather.configure(this.snapshot?.weather,this.windowVisible);this.workspaces?.setHostVisible(this.windowVisible&&this.route.kind==='workbench');this.onConsoleVisibility?.(this.visibleConsolePage);}
  takeStartupPage(snapshot: Snapshot): ConsolePage | null {
    if (this.startupApplied) return null;
    this.startupApplied = true;
    return this.main && this.revision === 0 && snapshot.startedWithoutPlugins ? 'plugins' : null;
  }
  updateSettingsNavigation(html:string) { updateDOM(this.settingsNavigation,html); }
  showWorkbench() {
    if(this.main&&!this.projection?.window.activeWorkspace)return;
    this.revision++;this.route={kind:'workbench'};this.syncVisibility();this.paint();
  }
  private paint() {
    const managing=this.route.kind==='console';
    this.root.querySelector<HTMLElement>('#management-console')!.hidden=!managing;
    this.content.hidden=managing;
    const selected=this.route.kind==='console'?this.route.page:'connections';
    this.catalog.hidden=!managing||selected!=='connections';this.page.hidden=!managing||selected==='connections';
    this.root.querySelector('#catalog-tab')!.setAttribute('aria-selected',String(managing));
    for(const node of this.root.querySelectorAll<HTMLElement>('[data-console-page]')) {
      node.setAttribute('aria-current',node.dataset.consolePage===selected&&selected!=='settings'?'page':'false');
      if(node.dataset.consolePage==='settings')node.setAttribute('aria-expanded',String(managing&&selected==='settings'));
    }
    this.settingsNavigation.hidden=!managing||selected!=='settings';
    if(this.settingsNavigation.hidden)for(const node of this.settingsNavigation.querySelectorAll('[aria-current]'))node.setAttribute('aria-current','false');
    this.root.querySelector<HTMLElement>('#return-workbench')!.hidden=!this.projection?.window.activeWorkspace;
    this.renderStatus();
    this.onNavigationChanged?.();
  }
  renderStatus() {
    const w=this.projection?.workspaces.find(w=>w.context.workspaceId===this.projection?.window.activeWorkspace);
    const t=this.snapshot?.network?.servers.find(t=>t.serverId===w?.context.serverId);
    const rate=(n:number)=>n<1024?`${n.toFixed(0)} B/s`:n<1048576?`${(n/1024).toFixed(1)} KiB/s`:`${(n/1048576).toFixed(1)} MiB/s`;
    const connection=this.connections?.views.find(v=>v.serverId===w?.context.serverId);
    const state=connectionPresentation(connection,w);
    const context=w?e(JSON.stringify(w.context)):'';
    updateDOM(this.root.querySelector('#shell-status')!,this.route.kind==='workbench'&&w?`<span class="health-dot ${w.connected?'good':'warning'}"></span><span class="shell-endpoint" title="${e(w.endpoint)}">${e(w.endpoint)}</span><span class="shell-connection-state" role="status" title="${e(state.attemptResult||state.label)}">${e(state.label)}${state.attemptResult?` · ${e(state.attemptResult)}`:''}</span>${state.canReconnect?`<button class="sd-status-action" data-reconnect-context="${context}" data-reconnect-server="${e(w.context.serverId)}">${ht("shell.reconnect",{},"重新连接")}</button>`:''}${state.last?`<button class="sd-status-action" data-connection-reason="${e(JSON.stringify(state.last.context))}">${ht("connection.end.details",{},"查看原因")}</button>`:''}<span class="grow"></span>${this.workspaces?.layoutSaveFailed?`<button class="sd-status-action" data-shell-retry-layout>${ht("shell.retry.saving.layout",{},"重试保存布局")}</button>`:''}<button class="sd-status-action" data-action="status">${this.networkStale?tr("shell.network.measurement.unavailable",{},"网络计量失效"):t?`↓ ${rate(t.receivedPerSecond)} ↑ ${rate(t.sentPerSecond)}`:tr("shell.network.measurement.needs.updating",{},"网络计量待更新")}</button>`:`<button class="sd-status-action" data-action="status"><span class="health-dot ${this.error?'warning':'good'}"></span>${this.error?tr("shell.a.read.needs.attention",{},"读取需关注"):'SoDeck'}</button><span>${ht("shell.connections.2",{count:(this.snapshot?.connectedServers??'—'),value2:(this.snapshot?.connectedServers??'—')},"{value2} 个连接")}</span><span class="grow"></span><span>${this.snapshot?`v${e(this.snapshot.version)}`:tr("shell.starting",{},"正在启动")}</span>`);
    this.root.querySelector('[data-shell-retry-layout]')?.addEventListener('click',()=>void this.workspaces?.retryLayoutSave());
  }
  read() {
    const application = this.readPart(tr("shell.application.state",{},"应用状态"), async () => {
      const application = await core.snapshot();
      if(this.disposed)return;
      if(application.locale)acceptLocale(application.locale);
      application.network=this.network;this.snapshot=application;applyTheme(application.preferences.theme);
      this.weather.configure(application.weather,this.windowVisible);
    });
    this.readPart(tr("shell.update.state",{},"更新状态"), async () => {
      const updates = await core.updates();
      return updates;
    });
    this.readPart(tr("shell.network.measurement",{},"网络计量"), async () => {
      try {
        const network = await core.network();
        if(this.disposed)return;
        this.networkStale=false;this.network=network;if(this.snapshot)this.snapshot.network=network;
      } catch(error) {this.networkStale=true;throw error;}
    });
    return application;
  }
  private readPart(part: string, read: () => Promise<UpdateSnapshot | void>): Promise<void> {
    if(this.disposed)return Promise.resolve();
    let state=this.reads.get(part);
    if(!state){state={busy:false,dirty:false};this.reads.set(part,state);}
    if(state.busy){state.dirty=true;return state.completion!;}
    state.busy=true;
    let updates: UpdateSnapshot | undefined;
    return state.completion=read().then(value=>{updates=value || undefined;this.readErrors.delete(part);},error=>{this.readErrors.set(part,String(error));}).finally(()=>{
      state!.busy=false;
      if(this.disposed)return;
      this.error=[...this.readErrors].map(([name,error])=>name+tr("shell.read.failed",{},"读取失败：")+error).join('；');
      this.renderStatus();this.onRead?.(updates);
      if(state!.dirty){state!.dirty=false;return this.readPart(part,read);}
    });
  }
  private refreshLanguage(){
    for(const [id,label] of consolePages){const node=this.root.querySelector<HTMLButtonElement>('[data-console-page="'+id+'"]')!;const text=tr('shell.'+id,{},label);node.title=text;node.querySelector('span')!.textContent=text;}
    const attribute=(selector:string,name:string,key:string)=>this.root.querySelector(selector)?.setAttribute(name,tr(key));
    attribute('#catalog-tab','aria-label','shell.console');attribute('#server-tabs','aria-label','shell.workspaces');attribute('.global-tools','aria-label','shell.tools');attribute('.console-nav','aria-label','shell.management');attribute('#console-settings-nav','aria-label','shell.settingsCategories');
    attribute('[data-action="minimize"]','aria-label','shell.minimize');attribute('[data-action="maximize"]','aria-label','shell.maximize');attribute('[data-action="close-window"]','aria-label','shell.close');
    const label=tr(this.main?'shell.connect':'shell.choose');this.pickerButton.title=label;this.pickerButton.setAttribute('aria-label',label);
    const settings=this.root.querySelector('#settings-button');if(settings){const text=[...settings.childNodes].find(n=>n.nodeType===Node.TEXT_NODE);if(text)text.textContent=tr('shell.settings');}
    this.root.querySelector('#return-workbench span')!.textContent=tr('shell.back');
    this.root.querySelector('#message-count')!.textContent=tr('shell.messages');
  }
  private setBlocked(blocked:boolean) {for(const selector of ['.topbar','#management-console','#shell-status'])this.root.querySelector<HTMLElement>(selector)!.inert=blocked;}
  dispose(){this.disposed=true;this.weather.dispose();this.localeUnsubscribe();}
}

import { invoke } from '@tauri-apps/api/core';
const coreFocus=(context:Context)=>invoke('connection',{command:{op:'focus',context}});
