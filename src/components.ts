import {t as tr,ht} from './localization.ts';
import {surfaceError} from "./plugin-errors";
import {locale,subscribeLocale} from './localization.ts';
import { convertFileSrc } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { subscribeTheme, themeTokens } from "./theme";
import { ClipboardBridge } from "./clipboard";
import { LocalFileDrop } from "./local-files";
import { ComponentData } from "./component-data";
import { ComponentState } from "./component-state";
import { attachMenuPosition, type MenuPosition, type MenuReference } from "./menu-position.js";
import { escape as e, icon } from "./ui";
import {resourceIcon} from './plugin-icons';
import { updateDOM, DomRegion,withLanguageUpdate } from "./dom-update";
import type { Context, Projection, Workspace } from "./workspaces";
import type { CloseTarget, ExpectedTab } from "./close";
import {SidebarWorkbench} from './sidebar-workbench';
import {activeTool,dockLocations,toolLocation,sidebarViewIds,type CenterNode,type ViewGroup,type WorkbenchHost,type Definition,type View,type ToolEntry,type DockLocation,type PanelSide,type PanelZone} from './workbench-model';
export type {CenterNode,ViewGroup,WorkbenchHost} from './workbench-model';
import { TabStrip, tabControls } from './tab-strip';
import { TabPicker, type TabRecord } from './tab-picker';
import {centerMinimum,effectiveRatio,ratioBounds,splitNode,splitWidth,withSplit} from './center-layout';
import { WorkbenchDrag, type DropPreview } from './workbench-drag';
import { animateMotion, cancelMotion, captureMotion, enterMotion } from './motion.js';
import { PageCreation, type ActionDefinition, type ActionResult } from './page-creation';
import { sameContext, type HostTabTarget, type TabTarget, type PageNavigation } from './tab-navigation';
import { TabCloseGesture } from './tab-close-gesture';

type Call = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
interface Preference { side: string; pinned: boolean; startup: string; order: number }
interface Transfer {closeOwner?:string;id:string;workspaceId:string;source:string;target:string;viewIds:string[];phase:"preparing"|"draining"|"restoring"}
interface ReturnLocation {windowId:string;groupId?:string;side?:string;zone?:string}
interface ToolResult {status:string;revision?:number;persistence?:string;error?:string;saveError?:string}
interface UiWorkspace {tools?:ToolEntry[];returnLocations?:Record<string,ReturnLocation>;groupReturnLocations?:Record<string,ReturnLocation>;unavailableTools?:{key:string;groupId?:string;side?:string;zone?:string}[];otherViews?:{id:string;definitionKey:string;title:string;windowId:string}[]; views: View[]; preferences: Record<string, Preference>; editor: string | null; host?:WorkbenchHost }
export interface UiProjection { definitions: Record<string, Definition>; actions?: Record<string, ActionDefinition>; defaultCreateAction?: string; pendingAction?: ActionResult[]; workspaces: Record<string, UiWorkspace>; error?: string; layoutSaveError?:string; transfers?:Transfer[] }
export interface WorkbenchSnapshot extends UiProjection { workspace:Projection }
interface ViewChange { windowId:string; surfaceId:string; viewId:string; context:Context; revision:string }
interface Attachment { surfaceId:string; data:unknown; view:View; readOnly?:boolean; capabilities?:{viewRead?:boolean;viewChanged?:boolean} }
interface Surface { released?:boolean; viewChanged?:boolean; readOnly?:boolean; readPending?:number; transferEpoch?:string; node: HTMLDivElement; frame: HTMLIFrameElement; view: View; token?: string; chain: Promise<unknown>; deferred: Map<string,MessageEvent>; visible: boolean; initialized: boolean; mounted?: boolean; acceptsLocalFiles?: boolean; focusPending?: number; activationPending?:number; activationEpoch?:number; flushable?: boolean; flushing?: {id: string; done: (error?: string) => void}; timeout: ReturnType<typeof setTimeout> }
interface Shell { region: DomRegion; tabStrips?: Map<string, {strip?:TabStrip;scroll:number;active:string|null;seen?:boolean}>; node: HTMLElement; surfaces: Map<string, Surface>; observer: ResizeObserver; workspace: Workspace; ui: UiWorkspace; railCapacity?: number; layoutFrame?: number; motionKey?: string; layoutBefore?: Map<Element, DOMRect>; sidebar:SidebarWorkbench; renderedSlots?:Map<string,string>; closingSlots?:Map<string,{id:string;slot:Element}> }
interface MenuEntry { label: string; action: () => Promise<unknown>; extra?: MenuEntry; checked?: boolean; disabled?: boolean; separatorBefore?: boolean }
const empty = (): UiWorkspace => ({ views: [], preferences: {}, editor: null });

/** Shell and frames have different lifetimes. Rendering chrome never reconstructs a mounted iframe. */
export class Components {
  private tabClose: TabCloseGesture;
  private closingTabs = new Set<string>();
  private fileDrop = new LocalFileDrop(event => {
    for (const shell of this.shells.values()) for (const surface of shell.surfaces.values()) {
      if (!surface.visible || !surface.mounted || !surface.acceptsLocalFiles) continue;
      const rect = surface.frame.getBoundingClientRect(), ratio = window.devicePixelRatio || 1;
      const x = (event.position?.x ?? -1) / ratio - rect.left;
      const y = (event.position?.y ?? -1) / ratio - rect.top;
      const inside = x >= 0 && y >= 0 && x < rect.width && y < rect.height;
      this.post(surface, { type: "localFileDrop", dropId: event.dropId, dropType: inside ? event.type : "leave", x, y });
    }
  });
  private clipboard = new ClipboardBridge(() => this.call<string>("clipboard_text", {operation:"read"}), text => this.call<void>("clipboard_text", {operation:"write",text}));
  private data: ComponentData;
  private shared: ComponentState;
  private surfaceLayer=document.createElement("div");
  private splitGesture?:{shell:Shell;cancel:()=>void};
  private shells = new Map<string, Shell>();
  private definitions: Record<string, Definition> = {};
  private state?: Projection;
  private menu?: HTMLElement;
  private menuAnchor?: HTMLElement;
  private menuPosition?: MenuPosition;
  private boundTabs = new WeakSet<Element>();
  private disposed = false;
  private picker?: TabPicker;
  private transfers:Transfer[]=[];
  private transferJobs=new Set<string>();
  private movingViews=new Set<string>();
  private pendingMoves=new Map<string,Promise<void>>();
  private creation:PageCreation;
  private defaultAction?: ActionDefinition;
  private actions:Record<string,ActionDefinition>={};
  private layoutError?: string;
  layoutSaveFailed=false;
  private focusEpoch = 0;
  private interactedViews=new Map<string,string>();
  private interaction = () => { this.focusEpoch++; this.clipboard.retain(); };
  private localeUnsubscribe?:()=>void;
  private themeUnsubscribe?: () => void;
  private hostVisible = true;
  private attaching = new Map<string, Promise<void>>();
  private viewListener?: Promise<void>;
  private stopChanges?: UnlistenFn;
  private stopFocus?: UnlistenFn;
  private settingsListener?: UnlistenFn;
  private locateListener?:UnlistenFn;
  onNavigationChanged?:()=>void;
  onPluginRequested?:(id?:string)=>void;
  constructor(private content: HTMLElement, private call: Call, private notify: (message: string) => void, private refresh: () => Promise<void>, private requestClose: (target: CloseTarget, expected?: ExpectedTab) => Promise<boolean>, private drag: WorkbenchDrag) {
    this.tabClose = new TabCloseGesture(content, tab => {
      const shell = this.shells.get(tab.closest<HTMLElement>('.server-workbench')?.dataset.id ?? '');
      const id = tab.dataset.view, target = shell && id ? this.pageTarget(shell,id) : undefined;
      if (!id || !target) return;
      return {valid:()=>this.canClosePageTab(target,id),close:()=>this.run(()=>this.closePageTab(target,id))};
    });
    this.surfaceLayer.className="component-surfaces";content.append(this.surfaceLayer);
    this.data = new ComponentData(call);
    this.shared = new ComponentState(call);
    this.creation=new PageCreation(args=>this.command(args),(result,epoch)=>this.finishAction(result,epoch),()=>{if(this.disposed)return;for(const shell of this.shells.values())this.paint(shell);this.onNavigationChanged?.();},notify);
    void listen<{pluginId:string}>("core-settings-changed", event => {
      for (const shell of this.shells.values()) for (const surface of shell.surfaces.values()) if (surface.token && this.definitions[surface.view.definitionKey]?.pluginId === event.payload.pluginId) void this.refreshSettings(surface);
    }).then(unlisten => {if(this.disposed)unlisten();else this.settingsListener=unlisten;}).catch(()=>{});
    void listen<{workspaceId:string;viewId:string}>("workbench-locate-view",event=>{void this.refresh().then(()=>{const surface=this.shells.get(event.payload.workspaceId)?.surfaces.get(event.payload.viewId);if(surface)this.focusSurface(surface,true);});}).then(unlisten=>{if(this.disposed)unlisten();else this.locateListener=unlisten;});
    window.addEventListener("message", this.message);
    this.themeUnsubscribe=subscribeTheme(()=>this.broadcast());
    this.localeUnsubscribe=subscribeLocale(()=>withLanguageUpdate(()=>{this.closeMenu();for(const shell of this.shells.values()){for(const surface of shell.surfaces.values())this.post(surface,{type:'localeChanged',locale:locale()});this.paint(shell);}void this.refresh();}));
    content.addEventListener("click", event => {
      const button = (event.target as Element).closest<HTMLElement>("[data-component-action]");
      const shell = button?.closest<HTMLElement>(".server-workbench");
      if (button && shell) void this.run(() => this.action(shell.dataset.id!, button.dataset.componentAction!, button.dataset.key ?? "", button, (event as MouseEvent).detail === 0));
    });
    document.addEventListener("pointerdown", this.outside);
    document.addEventListener("pointerdown", this.interaction, true);
    document.addEventListener("keydown", this.interaction, true);
    content.addEventListener('pointerdown',this.dragDown);
    document.addEventListener('keydown',this.layoutKey);
    window.addEventListener('blur',this.cancelGestures);
    content.addEventListener('contextmenu',this.toolMenuEvent);content.addEventListener('keydown',this.toolMenuEvent);
  }
  private invoke<T>(operation: string, args: Record<string, unknown> = {}) { return this.call<T>("component_ui", { operation, args }); }
  async sync(state: Projection, ui:UiProjection) {
    if(this.state?.window.activeWorkspace!==state.window.activeWorkspace){this.closeMenu();this.cancelSidebarGestures();}
    if (this.disposed) return;
    if (!this.state) {
      void listen('tauri://focus', this.resumeVisibleViews, {target:{kind:'Window', label:state.window.id}})
        .then(stop => {if (this.disposed) stop(); else this.stopFocus = stop;}).catch(error=>this.notify(String(error)));
    }
    this.state = state; this.definitions = ui.definitions; this.transfers=ui.transfers??[];
    this.layoutSaveFailed=Boolean(ui.layoutSaveError);
    this.actions=ui.actions??{};
    this.defaultAction = ui.defaultCreateAction ? ui.actions?.[ui.defaultCreateAction] : undefined;
    if (ui.error && ui.error !== this.layoutError) { this.layoutError = ui.error; this.notify(ui.error); }
    const incomingWorkspaces=state.incomingWorkspaces??(state.incoming?[state.incoming]:[]);
    const wanted = [...state.workspaces, ...incomingWorkspaces.filter(w=>!state.workspaces.some(active=>active.context.workspaceId===w.context.workspaceId))];
    this.creation.restore(ui.pendingAction??[],wanted.map(w=>w.context));
    for (const [id, shell] of this.shells) if (!wanted.some(w => w.context.workspaceId === id)) { this.destroy(shell); this.shells.delete(id); }
    this.content.querySelector(".receiving-workspace")?.remove();
    for (const w of wanted) {
      const id = w.context.workspaceId;
      let shell = this.shells.get(id);
      if (!shell) {
        const node = document.createElement("section"); node.className = "server-workbench"; node.dataset.id = id;
        const panel=(side:string)=>'<aside class="workbench-panel '+side+'-panel sd-edge-'+(side==='left'?'right':'left')+'">'+['top','bottom'].map(zone=>'<section class="workbench-panel-content" data-panel-zone="'+zone+'" data-side="'+side+'"><header class="sd-panel-header sd-edge-bottom"></header><div class="component-slot"></div></section>'+(zone==='top'?'<div class="sidebar-ratio" role="separator" tabindex="0" data-sidebar-size="ratio" data-side="'+side+'" aria-orientation="horizontal" aria-label="'+ht('sidebar.resize.height')+'"></div>':'')).join('')+'<div role="separator" tabindex="0" data-sidebar-size="width" data-side="'+side+'" aria-orientation="vertical" aria-label="'+ht('components.'+side+'.panel.width')+'"></div></aside>';
        node.innerHTML='<aside class="workbench-rail left-rail sd-edge-right"></aside>'+panel('left')+'<section class="workbench-center workbench-layout"></section>'+panel('right')+'<aside class="workbench-rail right-rail sd-edge-left"></aside>';
        const observer = new ResizeObserver(() => this.scheduleLayout(id)); observer.observe(node);
        node.querySelectorAll(".component-slot").forEach(slot => observer.observe(slot));
        shell = { region: new DomRegion(node, () => this.paint(shell!)), node, surfaces: new Map(), observer, workspace: w, ui: empty(),sidebar:undefined! };
        shell.sidebar=new SidebarWorkbench(node,id,(target,html)=>shell!.region.update(target as HTMLElement,html),()=>this.scheduleLayout(id),action=>this.sidebarAction(shell!,action),()=>{void this.drag.cancel();this.cancelSizeGesture();},this.notify);
        this.shells.set(id, shell); this.content.append(node);
      }
      if (shell.workspace.connected !== w.connected) for (const surface of shell.surfaces.values()) this.post(surface, {type: "connectionChanged", connected: w.connected&&!surface.view.endedTarget,workspaceConnected:w.connected});
      shell.workspace = w; shell.ui = ui.workspaces[id] ?? empty();

      const incoming = incomingWorkspaces.some(w=>w.context.workspaceId===id) && !state.workspaces.some(w=>w.context.workspaceId===id);
      shell.node.hidden = !incoming && state.window.activeWorkspace !== id;
      shell.node.classList.toggle("incoming-component-workspace", incoming);
      shell.node.setAttribute("aria-label", tr("components.workspace.for",{value0:(w.name)},"{value0} 的工作区"));
      this.paint(shell);
      this.setCloseBlocked([...this.closeBlocked]);
    }
    this.tabClose.validate();
    if (!wanted.length) { const placeholder = document.createElement("div"); placeholder.className = "workspace-empty receiving-workspace"; placeholder.textContent = tr("components.no.workspace.in.this.window",{},"此窗口没有工作区"); this.content.append(placeholder); }
    this.drag.validate();
    this.syncTransfers();
    this.onNavigationChanged?.();
  }
  private paint(shell: Shell) {
    const { node, ui: w } = shell;
    node.setAttribute('aria-label',tr('components.workspace.for',{value0:shell.workspace.name}));
    shell.layoutBefore ??= captureMotion(node, '.view-group');
    if(w.host)shell.sidebar.paint(w.host,w.views,this.definitions,w.tools??[],w.unavailableTools??[]);
    this.paintCenter(shell);
    for (const [id, surface] of shell.surfaces) if (!w.views.some(v => v.id === id)) { this.removeSurface(surface); shell.surfaces.delete(id); }
    for (const v of w.views) {
      if (v.uiRequested === false) continue;
      const d = this.definitions[v.definitionKey]; if (!d) continue;
      let surface = shell.surfaces.get(v.id);
      if (surface && surface.view.pluginInstanceId !== v.pluginInstanceId) { this.removeSurface(surface); shell.surfaces.delete(v.id); surface = undefined; }
      if (surface && !sameContext(surface.view.context, v.context)) {
        if(surface.token)this.clipboard.discard(surface.token);
        this.post(surface, {type: "contextChanged", context: v.context});
        this.removeSurface(surface);shell.surfaces.delete(v.id);surface=undefined;
      }
      if (!surface) {
        const host = document.createElement("div"); host.className = "component-surface"; host.dataset.viewId = v.id; host.setAttribute("aria-busy", "true");
        const frame = document.createElement("iframe"); frame.title = this.viewTitle(v)+(v.endedTarget?"":` · ${shell.workspace.name}`);
        frame.allow = "clipboard-write";
        frame.src = new URL(`${d.pluginId}/${d.entry}`, convertFileSrc("", "sodeck-plugin")).href;
        if(d.container === "dialog") {
          const modal=document.createElement("dialog"); modal.className="plugin-view-dialog";modal.setAttribute("aria-label",v.title);
          const header=document.createElement("header"),title=document.createElement("span"),close=document.createElement("button");title.textContent=v.title;close.textContent="×";close.setAttribute("aria-label",tr("components.close.dialog",{},"关闭弹窗"));
          const requestClose=()=>void this.run(()=>this.closeView(v.id));
          close.addEventListener("click",requestClose);modal.addEventListener("cancel",event=>{event.preventDefault();requestClose();});header.append(title,close);modal.append(header,frame);host.append(modal);
        } else host.append(frame);
        this.surfaceLayer.append(host);
        surface = { node: host, frame, view: v, chain: Promise.resolve(), deferred:new Map(), visible: false, initialized: false, timeout: setTimeout(() => this.surfaceError(surface!, tr("components.component.ui.was.not.ready.within.8.seconds",{},"组件界面未在 8 秒内就绪")), 8000) };
        surface.transferEpoch=this.transfers.find(t=>t.target===this.state?.window.id&&t.viewIds.includes(v.id)&&t.phase==="restoring")?.id;
        shell.surfaces.set(v.id, surface);
      }
      const transfer=this.transfers.find(t=>t.target===this.state?.window.id&&t.viewIds.includes(v.id));
      const epoch=transfer?.phase==='restoring'?transfer.id:undefined;
      if(surface.transferEpoch!==epoch&&epoch){this.removeSurface(surface);shell.surfaces.delete(v.id);queueMicrotask(()=>this.paint(shell));continue;}
      surface.transferEpoch=epoch;
      surface.readOnly=Boolean(transfer);
      if(v.endedTarget&&!surface.view.endedTarget)this.post(surface,{type:'connectionChanged',connected:false,workspaceConnected:shell.workspace.connected,connectionEnded:true,target:v.endedTarget});
      surface.view = v;
      surface.frame.title = this.viewTitle(v)+(v.endedTarget?"":` · ${shell.workspace.name}`);
      const modal=surface.node.querySelector<HTMLDialogElement>('.plugin-view-dialog');
      if(modal){modal.setAttribute('aria-label',v.title);modal.querySelector('header span')!.textContent=v.title;modal.querySelector('header button')!.setAttribute('aria-label',tr('components.close.dialog'));}
      if (!d.available) this.surfaceError(surface, tr("components.plugin.stopped.page.state.is.preserved.check.application",{},"插件已停止，页面状态仍保留。请查看应用状态与日志。"));
    }
    this.scheduleLayout(shell.workspace.context.workspaceId);
  }
  private viewTitle(view:View) {
    const target=view.endedTarget;if(!target)return view.title;
    const host=target.host.includes(':')?`[${target.host}]`:target.host;
    return `${view.title} · ${tr('connectionChange.history',{},'原连接')} ${target.name} (${target.username?target.username+'@':''}${host}:${target.port})`;
  }
  private paintCenter(shell:Shell) {
    if(this.splitGesture?.shell===shell)return;
    const host=shell.ui.host,center=shell.node.querySelector<HTMLElement>(".workbench-center")!;
    if(!host){shell.region.update(center,`<div class="workspace-empty">${ht("components.preparing.workbench",{},"正在准备工作台…")}</div>`);return;}
    const scrolls=new Map([...center.querySelectorAll<HTMLElement>(".view-group")].map(g=>[g.dataset.group,g.querySelector(".component-tab-list")?.scrollLeft??0]));
    const strips = shell.tabStrips ??= new Map();
    for (const [key, saved] of strips) {
      if (saved.strip) saved.scroll = saved.strip.viewport.scrollLeft;
      if (!key.startsWith(host.id + ':') || !host.groups[key.slice(host.id.length + 1)]) { saved.strip?.dispose(); strips.delete(key); }
    }
    const group=(id:string)=>{
      const g=host.groups[id],pages=g.viewIds.map(id=>shell.ui.views.find(v=>v.id===id)).filter(Boolean) as View[];
      const missing=(shell.ui.unavailableTools??[]).filter(t=>t.groupId===id);
      const create=this.createState({context:shell.workspace.context,hostId:host.id,groupId:id});
      const canCreate=create.enabled,createTitle=create.reason||create.title;
      return `<section class="view-group ${host.focusedGroupId===id?'focused':''}" data-group="${e(id)}" aria-label="${ht("components.tab.group",{},"标签组")}"><header class="component-tabs sd-tab-strip sd-edge-bottom" tabindex="0" aria-label="${ht("components.split.tab.bar",{},"分屏标签栏")}"><div class="tab-navigation"><div class="component-tab-list" role="tablist" aria-label="${ht("components.pages.in.tab.group",{},"标签组页面")}">${missing.map(t=>`<button class="sd-quiet" data-tab-id="missing:${e(t.key)}" disabled title="${ht("components.is.not.installed.or.enabled",{value1:(e(t.key))},"{value1} 未安装或未启用")}">${icon('plug')}${e(t.key)}</button>`).join('')}${pages.map(v=>`<div class="component-tab sd-tab ${g.activeViewId===v.id?'selected':''}" data-motion="item" data-view="${e(v.id)}" data-tab-id="${e(v.id)}" title="${e(this.viewTitle(v))} · ${ht(this.definitions[v.definitionKey]?.container==='sidebar'?'tabs.middle.hide':'tabs.middle.close')}"><button role="tab" aria-selected="${g.activeViewId===v.id}" tabindex="${g.activeViewId===v.id?0:-1}" data-component-action="select" data-key="${e(v.id)}" title="${e(this.viewTitle(v))} · ${ht(this.definitions[v.definitionKey]?.container==='sidebar'?'tabs.middle.hide':'tabs.middle.close')}">${icon(resourceIcon(this.definitions[v.definitionKey]?.iconUrl,this.definitions[v.definitionKey]?.icon))}<span>${e(this.viewTitle(v))}${v.dirty?' ●':''}</span></button><button class="sd-icon" data-component-action="close" data-key="${e(v.id)}" ${this.canClosePageTab({context:shell.workspace.context,hostId:host.id,groupId:id},v.id)?'':'disabled'} aria-label="${this.definitions[v.definitionKey]?.container==='sidebar'?tr("components.hide",{},"隐藏"):tr("components.close",{},"关闭")} ${e(this.viewTitle(v))}">${icon('close')}</button></div>`).join('')}</div>${tabControls(tr("components.pages.in.this.group",{},"本组页面"),'components.pages.in.this.group')}</div><button class="sd-icon" data-component-action="create" title="${e(createTitle)}" aria-label="${e(this.defaultAction?.title||tr("components.new.page",{},"新建页面"))}" ${canCreate?'':'disabled'}>${icon('plus')}</button></header><div class="component-slot central-slot">${missing.map(t=>`<div class="unavailable-tool" role="status">${icon('plug')}<span>${ht("components.is.not.installed.or.enabled.tool.position.is",{value1:(e(t.key))},"{value1} 未安装或未启用；已保留此工具位置。")}</span></div>`).join('')}${pages.length?'':`<div class="workspace-empty"><p>${shell.workspace.connected?tr("components.click.to.create.a.page.or.drag.a",{},"点击＋新建，或拖入标签。"):tr("components.disconnected.you.can.still.arrange.splits",{},"连接已断开；仍可整理分屏。")}</p></div>`}</div></section>`;
    };
    const render=(n:CenterNode,width:number,height:number):string=>{
      if(n.type==='group')return group(n.groupId);
      const ratio=effectiveRatio(n,width,height),bounds=ratioBounds(n,width,height),space=(n.axis==='x'?width:height)-splitWidth;
      return `<div class="workbench-split axis-${n.axis}" data-split="${e(n.id)}" data-axis="${n.axis}" style="${n.axis==='x'?'grid-template-columns':'grid-template-rows'}:minmax(0,${ratio}fr) ${splitWidth}px minmax(0,${1-ratio}fr)">${render(n.first,n.axis==='x'?space*ratio:width,n.axis==='y'?space*ratio:height)}<div class="split-handle" role="separator" tabindex="0" data-split-ratio="${e(n.id)}" aria-label="${ht("components.adjust.split.ratio",{value9:(n.axis==='x'?tr("components.horizontal",{},"左右"):tr("components.vertical",{},"上下"))},"调整{value9}分屏比例")}" aria-orientation="${n.axis==='x'?'vertical':'horizontal'}" aria-valuemin="${Math.ceil(bounds.min*100)}" aria-valuemax="${Math.floor(bounds.max*100)}" aria-valuenow="${Math.round(ratio*100)}"></div>${render(n.second,n.axis==='x'?space*(1-ratio):width,n.axis==='y'?space*(1-ratio):height)}</div>`;
    };
    const minimum=centerMinimum(host.center);
    const compact=center.clientWidth>0&&(center.clientWidth<minimum.width||center.clientHeight<minimum.height)&&Object.keys(host.groups).length>1;
    const zoom=host.zoomGroupId||(compact?host.focusedGroupId:null);
    const hiddenViews=zoom?Object.values(host.groups).filter(g=>g.id!==zoom).flatMap(g=>g.viewIds).map(id=>shell.ui.views.find(v=>v.id===id)).filter(Boolean) as View[]:[];
    const hiddenStatus=[hiddenViews.filter(v=>v.dirty).length?tr("components.unsaved.pages",{count:(hiddenViews.filter(v=>v.dirty).length),value0:(hiddenViews.filter(v=>v.dirty).length)},"{value0} 页未保存"):'',hiddenViews.filter(v=>v.error).length?tr("components.pages.with.errors",{count:(hiddenViews.filter(v=>v.error).length),value0:(hiddenViews.filter(v=>v.error).length)},"{value0} 页错误"):''].filter(Boolean).join(' · ');
    shell.region.update(center,zoom?`<div class="compact-group-bar"><span role="status">${ht("components.current.split",{value0:(hiddenStatus?tr("components.other.split",{value0:(e(hiddenStatus))}," · 其他分屏：{value0}"):'')},"当前分屏{value0}")}</span><button class="sd-quiet" data-component-action="hidden-groups">${ht("components.other.splits",{value1:(Object.keys(host.groups).length-1)},"其他分屏（{value1}）")}</button></div>${group(zoom)}`:render(host.center,center.clientWidth,center.clientHeight));
    for(const node of center.querySelectorAll<HTMLElement>(".view-group")){
      const list=node.querySelector<HTMLElement>(".component-tab-list")!, key=host.id+':'+node.dataset.group;
      let saved=strips.get(key);
      if (!saved) {saved={scroll:scrolls.get(node.dataset.group)??0,active:null};strips.set(key,saved);}
      if (saved.strip?.viewport!==list) {
        saved.strip?.dispose(); list.scrollLeft=saved.scroll;
        saved.strip=new TabStrip(list,node.querySelector<HTMLElement>('.tab-controls')!,()=>{saved!.scroll=list.scrollLeft;this.content.dispatchEvent(new Event('tab-geometry-changed'));});
        saved.strip.update(saved.active,false);
      }
      const active=host.groups[node.dataset.group!].activeViewId, pendingEpoch=this.creation.focusEpoch(shell.workspace.context);
      saved.strip.pause(shell.node.hidden);
      if(!shell.node.hidden){saved.strip.update(active,pendingEpoch===undefined || pendingEpoch===this.focusEpoch);if(!saved.seen)saved.strip.reveal(active,false);saved.seen=true;}
      else if(saved.seen)saved.strip.update(active,false);
      saved.active=active;
      if(this.boundTabs.has(node))continue;this.boundTabs.add(node);
      node.querySelector('[data-tab-action="pick"]')?.addEventListener('click',event=>{event.stopPropagation();this.pagesPicker(shell,node.dataset.group!,(event.currentTarget as HTMLElement));});
      node.addEventListener("contextmenu",event=>{const target=event.target as Element,header=target.closest<HTMLElement>('.component-tabs');if(!header)return;event.preventDefault();const tab=target.closest<HTMLElement>("[data-view]"),anchor=tab?.querySelector<HTMLElement>('[role="tab"]')??header,reference={x:event.clientX,y:event.clientY,contextElement:anchor};if(tab)this.viewMenu(shell,tab.dataset.view!,anchor,false,reference);else this.groupMenu(shell,node.dataset.group!,anchor,false,reference);});
      node.addEventListener('keydown',event=>{if(event.key!=='ContextMenu'&&!(event.shiftKey&&event.key==='F10'))return;const target=event.target as Element,header=target.closest<HTMLElement>('.component-tabs');if(!header)return;event.preventDefault();event.stopPropagation();const tab=target.closest<HTMLElement>('[data-view]'),anchor=tab?.querySelector<HTMLElement>('[role="tab"]')??header;if(tab)this.viewMenu(shell,tab.dataset.view!,anchor,true);else this.groupMenu(shell,node.dataset.group!,anchor,true);});
      list.addEventListener("keydown",event=>{if(!(event.target as Element).closest('[role="tab"]'))return;if(!['ArrowLeft','ArrowRight','Home','End'].includes(event.key))return;event.preventDefault();const g=shell.ui.host!.groups[node.dataset.group!],at=g.viewIds.indexOf(g.activeViewId??'');const index=event.key==='Home'?0:event.key==='End'?g.viewIds.length-1:(at+(event.key==='ArrowRight'?1:-1)+g.viewIds.length)%g.viewIds.length;const id=g.viewIds[index];if(id){const target=this.pageTarget(shell,id);if(target)void this.run(()=>this.selectPage(target,id,'tab'));}});
    }
    for (const saved of strips.values()) if (saved.strip && !saved.strip.viewport.isConnected) {saved.strip.dispose();saved.strip=undefined;}
    this.picker?.update();
    for(const handle of center.querySelectorAll<HTMLElement>("[data-split-ratio]"))if(!this.boundTabs.has(handle)){
      this.boundTabs.add(handle);handle.addEventListener('pointerdown',event=>this.splitResize(shell,handle,event));
      handle.addEventListener('dblclick',()=>void this.run(()=>this.perform(shell,{op:'splitRatio',splitId:handle.dataset.splitRatio,ratio:.5})));
      handle.addEventListener('keydown',event=>{if(!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','Home','End'].includes(event.key))return;event.preventDefault();const min=Number(handle.getAttribute('aria-valuemin'))/100,max=Number(handle.getAttribute('aria-valuemax'))/100;const ratio=event.key==='Home'?min:event.key==='End'?max:Number(handle.getAttribute('aria-valuenow'))/100+(['ArrowRight','ArrowDown'].includes(event.key)?1:-1)*(event.shiftKey?.1:.05);void this.run(()=>this.perform(shell,{op:'splitRatio',splitId:handle.dataset.splitRatio,ratio:Math.max(min,Math.min(max,ratio))}));});
    }
  }
  private revealView(shell:Shell,id:string) { for(const saved of shell.tabStrips?.values()??[])saved.strip?.reveal(id); }
  private pagesPicker(shell:Shell,groupId:string,anchor:HTMLElement) {
    if(anchor.getAttribute('aria-expanded')==='true'){this.closeTabPicker();anchor.focus({preventScroll:true});return;}
    this.closeMenu();const hostId=shell.ui.host?.id;
    const records=():TabRecord[]=>{
      const group=shell.ui.host?.groups[groupId];if(!group)return [];
      return [...group.viewIds.flatMap(id=>{
        const v=shell.ui.views.find(v=>v.id===id);if(!v)return [];
        const d=this.definitions[v.definitionKey];
        return [{id,title:v.title,detail:v.resourceKey||d?.pluginName||d?.title||v.definitionKey,icon:resourceIcon(d?.iconUrl,d?.icon),current:group.activeViewId===id,status:[!shell.workspace.connected?tr("components.disconnected.2",{},"已断开"):'',v.dirty?tr("components.unsaved",{},"未保存"):'',v.error?tr("components.error.2",{},"错误"):'',!d?.available?tr("components.unavailable",{},"不可用"):'',v.busy?tr("components.busy",{},"忙碌"):''].filter(Boolean).join(' · '),disabled:!this.canClosePageTab({context:shell.workspace.context,hostId:hostId!,groupId},id),closeLabel:d?.container==='sidebar'?tr("components.hide",{},"隐藏"):tr("components.close",{},"关闭")}];
      }),...(shell.ui.unavailableTools??[]).filter(t=>t.groupId===groupId).map(t=>({id:'missing:'+t.key,title:t.key,detail:tr("components.not.installed.or.enabled",{},"未安装或未启用"),status:tr("components.unavailable",{},"不可用"),disabled:true,icon:'plug'}))];
    };
    this.picker=new TabPicker(anchor,()=>(tr("components.pages.in.this.group",{},"本组页面")),records,async id=>{const target=this.pageTarget(shell,id);if(target&&target.groupId===groupId)await this.run(()=>this.selectPage(target,id,'tab'));},
      id=>this.run(async()=>{const target=this.pageTarget(shell,id);if(target&&target.hostId===hostId&&target.groupId===groupId)await this.closePageTab(target,id);}),
      ()=>!shell.node.hidden&&shell.ui.host?.id===hostId&&Boolean(shell.ui.host?.groups[groupId])&&!document.querySelector('dialog[open]'),this.notify);
  }
  private splitResize(shell:Shell,handle:HTMLElement,event:PointerEvent) {
    if(event.button!==0||this.splitGesture)return;void this.drag.cancel();event.preventDefault();handle.setPointerCapture(event.pointerId);handle.focus();
    const node=handle.parentElement!,rect=node.getBoundingClientRect(),axis=node.dataset.axis,initial=Number(handle.getAttribute('aria-valuenow'))/100;let ratio=initial,finished=false;
    const move=(ev:PointerEvent)=>{if(ev.pointerId!==event.pointerId)return;const split=splitNode(shell.ui.host!.center,handle.dataset.splitRatio!);if(!split)return;ratio=effectiveRatio(split,rect.width,rect.height,axis==='x'?(ev.clientX-rect.left)/rect.width:(ev.clientY-rect.top)/rect.height);node.style.setProperty(axis==='x'?'grid-template-columns':'grid-template-rows',`minmax(0,${ratio}fr) ${splitWidth}px minmax(0,${1-ratio}fr)`);handle.setAttribute('aria-valuenow',String(Math.round(ratio*100)));this.scheduleLayout(shell.workspace.context.workspaceId);};
    const end=(commit:boolean)=>{if(finished)return;finished=true;handle.removeEventListener('pointermove',move);handle.removeEventListener('pointerup',up);handle.removeEventListener('pointercancel',cancel);handle.removeEventListener('lostpointercapture',cancel);if(handle.hasPointerCapture(event.pointerId))handle.releasePointerCapture(event.pointerId);
      const done=()=>{if(this.splitGesture?.shell===shell)this.splitGesture=undefined;this.paintCenter(shell);this.scheduleLayout(shell.workspace.context.workspaceId);};
      if(commit)void this.perform(shell,{op:'splitRatio',splitId:handle.dataset.splitRatio,ratio}).catch(error=>this.notify(String(error))).finally(done);else done();
    };
    const up=(ev:PointerEvent)=>{if(ev.pointerId===event.pointerId)end(true);},cancel=()=>end(false);
    this.splitGesture={shell,cancel};handle.addEventListener('pointermove',move);handle.addEventListener('pointerup',up);handle.addEventListener('pointercancel',cancel);handle.addEventListener('lostpointercapture',cancel);
  }
  private groupIds(node:CenterNode):string[] {return node.type==='group'?[node.groupId]:[...this.groupIds(node.first),...this.groupIds(node.second)];}
  private groupMenu(shell:Shell,id:string,anchor:HTMLElement,keyboard=false,reference:MenuReference=anchor) {
    this.cancelGestures();
    const host=shell.ui.host!,g=host.groups[id];if(!g)return;
    const order=this.groupIds(host.center),index=order.indexOf(id),target=order[index>0?index-1:index+1];
    const x=this.canSplit(shell,id,'x'),y=this.canSplit(shell,id,'y');
    const affected=[...g.viewIds,...(host.groups[target]?.viewIds??[])];
    const busy=()=>affected.some(id=>this.closeBlocked.has(id)||this.transfers.some(t=>t.viewIds.includes(id)))||[...this.pendingMoves.keys()].some(key=>key.startsWith(`${shell.workspace.context.workspaceId}:`));
    this.showMenu(anchor,[
      {label:tr("components.split.horizontally",{},"左右分屏"),disabled:!x||busy(),action:()=>this.perform(shell,{op:'split',axis:'x',groupId:id,revision:host.revision})},
      {label:tr("components.split.vertically",{},"上下分屏"),disabled:!y||busy(),action:()=>this.perform(shell,{op:'split',axis:'y',groupId:id,revision:host.revision})},
      ...(target?[{label:tr("components.remove.this.split",{},"取消此分屏"),disabled:busy(),separatorBefore:true,action:()=>this.perform(shell,{op:'mergeGroup',sourceGroupId:id,groupId:target,revision:host.revision})}]:[]),
    ],false,!x||!y?tr("components.not.enough.window.space.enlarge.the.window.to.2",{},"窗口空间不足，扩大窗口后再分屏。"):undefined,keyboard,reference,()=>shell.ui.host?.revision===host.revision&&!busy());
  }
  private returnEntry(shell:Shell,id:string):MenuEntry[] {
    const location=shell.ui.returnLocations?.[id],current=this.state?.window.id,wid=shell.workspace.context.workspaceId;
    const valid=(windowId:string)=>windowId!==current&&this.state?.windows?.some(w=>w.id===windowId&&w.ready&&w.workspaceIds.includes(wid));
    if(location&&valid(location.windowId))return [{label:tr("components.return.to.original.window",{},"返回原窗口"),action:()=>this.moveWindow(shell,{kind:'view',id},undefined,true)}];
    return valid('main')?[{label:tr("components.return.to.main.window",{},"返回主窗口"),action:()=>this.moveWindow(shell,{kind:'view',id},'main')}]:[];
  }
  private hiddenGroupsMenu(shell:Shell,anchor:HTMLElement,keyboard=false) {
    const host=shell.ui.host!;
    this.showMenu(anchor,this.groupIds(host.center).filter(id=>id!==host.focusedGroupId).map(id=>{
      const group=host.groups[id],views=group.viewIds.map(id=>shell.ui.views.find(v=>v.id===id)).filter(Boolean) as View[];
      return {label:(views.map(v=>v.title).join('、')||tr("components.empty.split",{},"空分屏"))+(views.some(v=>v.dirty)?tr("components.unsaved.2",{}," · 未保存"):'')+(views.some(v=>v.error)?tr("components.error",{}," · 错误"):''),action:async()=>{if(shell.ui.host?.zoomGroupId)await this.perform(shell,{op:'zoom',groupId:shell.ui.host.zoomGroupId});await this.perform(shell,{op:'focusGroup',groupId:id});}};
    }),false,undefined,keyboard);
  }
  private viewMenu(shell:Shell,id:string,anchor:HTMLElement,keyboard=false,reference:MenuReference=anchor) {
    this.cancelGestures();
    const host=shell.ui.host!,view=shell.ui.views.find(v=>v.id===id);if(!view)return;
    const group=Object.values(host.groups).find(g=>g.viewIds.includes(id));
    const closeTarget=this.pageTarget(shell,id);
    const tool=this.definitions[view.definitionKey]?.container==='sidebar';
    const canDetach=this.state?.window.id==='main'||this.state?.workspaces.length!==1||Object.keys(host.groups).length>1||sidebarViewIds(host).length>0||dockLocations.some(l=>host.sidebars[l.side][l.zone].entries.length>0)||(host.dialogs?.length??0)>0||Object.values(host.groups).some(g=>g.viewIds.some(v=>v!==id))||Boolean(shell.ui.unavailableTools?.length)||this.transfers.some(t=>t.workspaceId===shell.workspace.context.workspaceId);
    const x=this.canSplit(shell,group?.id??host.focusedGroupId,'x'),y=this.canSplit(shell,group?.id??host.focusedGroupId,'y');
    const busy=()=>this.closeBlocked.has(id)||this.transfers.some(t=>t.viewIds.includes(id))||[...this.pendingMoves.keys()].some(key=>key.startsWith(`${shell.workspace.context.workspaceId}:`));
    this.showMenu(anchor,[
      ...(tool?dockLocations.map(l=>({label:tr('sidebar.dock.'+l.side+'.'+l.zone),action:()=>this.perform(shell,{op:'dock',viewId:id,...l})})):[
        {label:tr("components.move.to.right.split",{},"移到右侧分屏"),disabled:!x,action:()=>this.perform(shell,{op:'split',axis:'x',groupId:group?.id,viewId:id})},
        {label:tr("components.move.to.lower.split",{},"移到下方分屏"),disabled:!y,action:()=>this.perform(shell,{op:'split',axis:'y',groupId:group?.id,viewId:id})},
      ]),
      ...(canDetach?[{label:tr("components.move.to.new.window",{},"移到新窗口"),action:()=>this.moveWindow(shell,{kind:'view',id})}]:[]),
      ...this.returnEntry(shell,id),
      {label:tool?tr("components.hide.tool",{},"隐藏工具"):tr("components.close.tab",{},"关闭标签"),disabled:!closeTarget||!this.canClosePageTab(closeTarget,id),separatorBefore:true,action:()=>closeTarget?this.closePageTab(closeTarget,id):Promise.resolve()},
    ].map((entry:MenuEntry)=>({...entry,disabled:entry.disabled||busy()})),false,!tool&&(!x||!y)?tr("components.not.enough.window.space.enlarge.the.window.to.2",{},"窗口空间不足，扩大窗口后再分屏。"):undefined,keyboard,reference,()=>shell.ui.host?.revision===host.revision&&shell.ui.views.some(v=>v.id===id)&&!busy());
  }
  async confirmMove(requestId:string,operation:()=>Promise<unknown>) {
    try { await operation(); }
    catch(error) {
      while(!this.disposed) {
        const receipt=await this.invoke<{status:string;error?:string}>('moveStatus',{id:requestId}).catch(()=>null);
        if(receipt?.status==='completed')break;
        if(receipt?.status!=='pending')throw new Error(receipt?.error||String(error));
        await new Promise(resolve=>setTimeout(resolve,300));
      }
    }
    if(!this.disposed)await this.refresh();
  }
  private moveWindow(shell:Shell,scope:{kind:'view'|'group'|'host';id?:string},target?:string,returnToSource=false) {
    const key=`${shell.workspace.context.workspaceId}:${scope.kind}:${scope.id??''}`;
    const pending=this.pendingMoves.get(key);if(pending)return pending;
    const requestId=crypto.randomUUID();
    const job=this.confirmMove(requestId,()=>this.call('workbench_move',{id:shell.workspace.context.workspaceId,context:shell.workspace.context,requestId,scope,target:target??null,destination:returnToSource?{returnToSource:true}:null})).finally(()=>this.pendingMoves.delete(key));
    this.pendingMoves.set(key,job);return job;
  }
  moveHost(id:string,target?:string) {const shell=this.shells.get(id);if(!shell)return Promise.reject(new Error(tr("components.workbench.closed",{},"工作台已关闭")));return this.moveWindow(shell,{kind:'host'},target);}
  returnWindow() {const existing=this.pendingMoves.get('@window');if(existing)return existing;const requestId=crypto.randomUUID(),job=this.confirmMove(requestId,()=>this.call('workbench_return_window',{requestId})).finally(()=>this.pendingMoves.delete('@window'));this.pendingMoves.set('@window',job);return job;}
  restoreLayout(id:string) {const shell=this.shells.get(id);if(!shell)return Promise.reject(new Error(tr("components.workbench.closed",{},"工作台已关闭")));return this.call('workbench_restore_layout',{context:shell.workspace.context});}
  private syncTransfers() {
    const previous=this.movingViews;
    this.movingViews=new Set(this.transfers.filter(t=>t.source===this.state?.window.id&&t.phase!=='preparing').flatMap(t=>t.viewIds));
    for(const shell of this.shells.values())for(const surface of shell.surfaces.values()){surface.node.inert=this.movingViews.has(surface.view.id)||Boolean(surface.readOnly)||this.closeBlocked.has(surface.view.id);if(previous.has(surface.view.id)&&!this.movingViews.has(surface.view.id)){this.post(surface,{type:'transferCancelled'});this.resumeRequests(surface);}}
    for(const transfer of this.transfers)if(transfer.source===this.state?.window.id&&transfer.phase==='draining'&&!transfer.closeOwner&&!this.transferJobs.has(transfer.id)){
      this.transferJobs.add(transfer.id);void this.flush(transfer.viewIds,true).then(()=>{if(!this.disposed&&this.transfers.some(t=>t.id===transfer.id&&t.phase==='draining'))return this.invoke('transferDrained',{id:transfer.id});}).catch(error=>{if(this.transfers.some(t=>t.id===transfer.id&&t.phase==='draining')){this.notify(String(error));return this.call('workspace_cancel_move',{id:transfer.workspaceId});}}).finally(()=>{void this.refresh();});
    }
    const live=new Set(this.transfers.map(t=>t.id));for(const id of this.transferJobs)if(!live.has(id))this.transferJobs.delete(id);
  }
  dropZones() {
    return [...this.shells.values()].filter(s=>!s.node.hidden&&!s.node.classList.contains('incoming-component-workspace')).flatMap(shell=>[...shell.node.querySelectorAll<HTMLElement>('.view-group')].map(group=>{
      const r=group.getBoundingClientRect(),rails=['left','right'].reduce((width,side)=>width+shell.node.querySelector(`.${side}-rail`)!.getBoundingClientRect().width,0);return {workspaceId:shell.workspace.context.workspaceId,groupId:group.dataset.group!,x:r.x,y:r.y,width:r.width,height:r.height,workspaceWidth:shell.node.clientWidth-rails,tabViewport:(()=>{const t=group.querySelector(".component-tab-list")!.getBoundingClientRect();return{x:t.x,y:t.y,width:t.width,height:t.height};})(),workspaceHeight:shell.node.querySelector<HTMLElement>('.workbench-center')!.clientHeight,tabs:[...group.querySelectorAll<HTMLElement>('[data-view]')].map(tab=>{const r=tab.getBoundingClientRect();return{id:tab.dataset.view!,center:r.x+r.width/2};})};
    }));
  }
  dockZones() {return [...this.shells.values()].filter(s=>!s.node.hidden&&!s.node.classList.contains('incoming-component-workspace')).flatMap(s=>s.sidebar.dockZones());}
  previewDrop(target:DropPreview) {
    if(target.kind==='group'){const groupId=target.groupId;if(![...this.shells.values()].some(shell=>this.hostVisible&&!shell.node.hidden&&!shell.node.classList.contains('incoming-component-workspace')&&shell.ui.host?.groups[groupId]))target={kind:'invalid'};}
    if(target.kind==='dock'){const shell=this.shells.get(target.workspaceId);if(!this.hostVisible||!shell||shell.node.hidden||shell.node.classList.contains('incoming-component-workspace'))target={kind:'invalid'};}
    for(const shell of this.shells.values())for(const [key,saved] of shell.tabStrips??[])saved.strip?.drag(target.kind==='group'&&target.edge==='tab'&&target.windowId===this.state?.window.id&&key===shell.ui.host?.id+':'+target.groupId?target.point??undefined:undefined);
    for(const shell of this.shells.values())this.previewTool(shell);
    for(const node of this.content.querySelectorAll<HTMLElement>('[data-drop-edge]'))delete node.dataset.dropEdge;
    for(const node of this.content.querySelectorAll<HTMLElement>('[data-dock-preview]'))delete node.dataset.dockPreview;
    this.content.querySelectorAll('.component-tab-list .tab-insertion').forEach(node=>node.remove());
    if(target.kind==='group'&&target.windowId===this.state?.window.id)this.content.querySelector<HTMLElement>(`.view-group[data-group="${CSS.escape(target.groupId)}"]`)?.setAttribute('data-drop-edge',target.edge);
    if(target.kind==='group'&&target.edge==='tab'&&target.windowId===this.state?.window.id){
      const list=this.content.querySelector<HTMLElement>(`.view-group[data-group="${CSS.escape(target.groupId)}"] .component-tab-list`);
      if(list){const tabs=[...list.querySelectorAll<HTMLElement>('[data-view]')].filter(t=>this.drag.source?.scope.kind!=='view'||t.dataset.view!==this.drag.source.scope.id),r=list.getBoundingClientRect(),x=tabs[target.index]?.getBoundingClientRect().left??tabs.at(-1)?.getBoundingClientRect().right??r.left;
        const line=document.createElement('span');line.className='tab-insertion';line.style.left=`${Math.max(0,Math.min(r.width-2,x-r.left))+list.scrollLeft}px`;list.append(line);}
    }
    if(target.kind==='dock'&&target.windowId===this.state?.window.id){const shell=this.shells.get(target.workspaceId);shell?.node.querySelector('.'+target.side+'-rail [data-tool-zone="'+target.zone+'"]')?.setAttribute('data-dock-preview','true');shell?.node.querySelector('.'+target.side+'-panel [data-panel-zone="'+target.zone+'"]')?.setAttribute('data-dock-preview','true');}
    if(target.kind==='dock'&&target.windowId===this.state?.window.id){const shell=this.shells.get(target.workspaceId);if(shell)this.previewTool(shell,{side:target.side,zone:target.zone,beforeKey:target.beforeToolKey??null});}
  }
  private dragDown=(event:PointerEvent)=>{
    if(event.button!==0||!event.isPrimary||!(event.buttons&1))return;
    if(document.querySelector('dialog[open], .modal-backdrop:not([hidden])'))return;
    const element=event.target as Element,button=element.closest<HTMLElement>('[data-tool-key]'),tab=element.closest<HTMLElement>('.component-tab'),group=element.closest<HTMLElement>('.view-group'),panel=element.closest<HTMLElement>('.workbench-panel header');
    if(tab&&element.closest('[data-component-action="close"]'))return;
    if(!tab&&!button&&element.closest('button'))return;
    if(!button&&!tab&&!panel&&(!group||!element.closest('.component-tabs')||element.closest('[data-component-action="create"]')))return;
    const shell=this.shells.get(element.closest<HTMLElement>('.server-workbench')?.dataset.id??'');if(!shell?.ui.host||shell.node.inert)return;
    if(button&&(button.matches(':disabled')||this.pendingMoves.has(`${shell.workspace.context.workspaceId}:tool:${button.dataset.toolKey}`)))return;
    const id=tab?.dataset.view||(panel?panel.closest<HTMLElement>('[data-panel-zone]')?.dataset.sidebarView:undefined);if(panel&&!id)return;
    const trigger=button??tab?.querySelector<HTMLElement>('[role="tab"]')??panel??group!;
    const scope=button?{kind:'tool' as const,id:button.dataset.toolKey!}:id?{kind:'view' as const,id}:{kind:'group' as const,id:group!.dataset.group!};
    const hostId=shell.ui.host.id,revision=shell.ui.host.revision,context=JSON.stringify(shell.workspace.context),instance=this.definitions[button?.dataset.toolKey??shell.ui.views.find(v=>v.id===id)?.definitionKey??'']?.pluginInstanceId;
    const affected=scope.kind==='group'?shell.ui.host.groups[scope.id]?.viewIds??[]:id?[id]:[];
    this.cancelResize();this.cancelSizeGesture();
    let target:ReturnType<Components['toolDrop']>;
    this.drag.begin(event, {
      workspaceId:shell.workspace.context.workspaceId,scope,trigger,threshold:6,
      label:button?this.definitions[scope.id]?.title??tr("components.tool",{},"工具"):id?shell.ui.views.find(v=>v.id===id)?.title??tr("components.page",{},"页面"):tr("components.tab.group",{},"标签组"),
      valid:()=>!this.disposed&&this.hostVisible&&this.shells.get(shell.workspace.context.workspaceId)===shell&&!shell.node.hidden&&!shell.node.inert&&this.state?.window.activeWorkspace===shell.workspace.context.workspaceId&&shell.ui.host?.id===hostId&&shell.ui.host.revision===revision&&JSON.stringify(shell.workspace.context)===context&&!affected.some(view=>this.closeBlocked.has(view)||this.transfers.some(t=>t.viewIds.includes(view)))&&(!instance||this.definitions[button?.dataset.toolKey??shell.ui.views.find(v=>v.id===id)?.definitionKey??'']?.pluginInstanceId===instance),
      start:()=>this.closeMenu(),confirm:(token,operation)=>this.confirmMove(token,operation),
      local:button?{preview:point=>{if(point)target=this.toolDrop(shell,point.x,point.y,scope.id);this.previewTool(shell,point?target:undefined);},commit:async()=>{if(target)await this.moveTool(shell,scope.id,target.side,target.zone,target.beforeKey,revision);}}:undefined,
    });
  };
  cancelSizeGesture() { this.splitGesture?.cancel(); }
  private cancelGestures=()=>{this.tabClose.cancel();this.closeMenu();this.cancelSizeGesture();void this.drag.cancel();};
  private toolMenuEvent=(event:MouseEvent|KeyboardEvent)=>{
    if(event instanceof KeyboardEvent && event.key!=='ContextMenu' && !(event.shiftKey&&event.key==='F10'))return;
    const element=event.target as Element,button=element.closest<HTMLElement>('[data-tool-key]')??element.closest<HTMLElement>('[data-panel-zone]')?.querySelector<HTMLElement>('[data-component-action="collapse"]');
    const shell=this.shells.get(button?.closest<HTMLElement>('.server-workbench')?.dataset.id??'');
    if(!button||!shell)return;event.preventDefault();this.toolMenu(shell,(button.dataset.toolKey??button.dataset.key)!,button,event instanceof KeyboardEvent);
  };
  private toolDrop(shell:Shell,x:number,y:number,key:string){return shell.sidebar.hit(x,y,key);}
  private previewTool(shell:Shell,target?:DockLocation&{beforeKey:string|null}){shell.sidebar.preview(target);}
  private layoutKey=(event:KeyboardEvent)=>{
    if(event.key==='Escape'&&this.splitGesture){event.preventDefault();this.splitGesture.cancel();return;}
    if(!(event.ctrlKey||event.metaKey)||!event.altKey)return;const shell=this.shells.get(this.state?.window.activeWorkspace??'');if(!shell?.ui.host)return;
    if(['h','v'].includes(event.key.toLowerCase())){event.preventDefault();void this.run(()=>this.perform(shell,{op:'split',groupId:shell.ui.host!.focusedGroupId,axis:event.key.toLowerCase()==='h'?'x':'y'}));}
    if(event.key.toLowerCase()==='z'){event.preventDefault();void this.run(()=>this.perform(shell,{op:'zoom',groupId:shell.ui.host!.focusedGroupId}));}
  };
  cancelSidebarGestures(){for(const shell of this.shells.values())shell.sidebar.cancel();}
  get sidebarBusy(){return [...this.shells.values()].some(s=>s.sidebar.busy);}
  private cancelResize(){this.cancelSidebarGestures();}
  private geometry(shell:Shell){
    const rails=['left','right'].reduce((sum,side)=>sum+shell.node.querySelector('.'+side+'-rail')!.getBoundingClientRect().width,0);
    const minimum=shell.ui.host&&!shell.ui.host.zoomGroupId?centerMinimum(shell.ui.host.center).width:320;
    return shell.sidebar.layout(shell.node.clientWidth-rails-Math.max(320,minimum),shell.node.clientHeight);
  }
  async flushLayouts(){await Promise.all([...this.shells.values()].map(s=>s.sidebar.flush()));}
  scheduleLayout(id: string) {
    const shell = this.shells.get(id); if (!shell || shell.layoutFrame !== undefined || this.disposed) return;
    shell.layoutFrame = requestAnimationFrame(() => { shell.layoutFrame = undefined; if (!this.disposed && this.shells.get(id) === shell) this.position(shell); });
  }
  private setSurfaceVisible(surface: Surface, visible: boolean) {
    if (surface.visible === visible) return;
    surface.visible = visible;
    if (!visible && surface.token) this.clipboard.discard(surface.token);
    this.post(surface, {type:"visibilityChanged", visible});
  }
  private position(shell: Shell) {
    if(!this.hostVisible) {
      cancelMotion(shell.node);
      for(const group of shell.node.querySelectorAll('.view-group'))cancelMotion(group);
      shell.motionKey=undefined;shell.layoutBefore=undefined;shell.closingSlots=undefined;
      for(const surface of shell.surfaces.values()) {
        const dialog=surface.node.querySelector<HTMLDialogElement>('dialog');
        if(dialog?.open)dialog.close();
        if(!dialog)surface.node.hidden=true;
        this.setSurfaceVisible(surface,false);
      }
      return;
    }
    const r = this.surfaceLayer.getBoundingClientRect(), w = shell.ui;
    const center=shell.node.querySelector<HTMLElement>(".workbench-center")!;
    const widths=shell.sidebar.widths(),geometry=this.geometry(shell);
    const {left,right}=geometry;
    const key=JSON.stringify([w.host?.center,w.host?.zoomGroupId,geometry.leftWidth,geometry.rightWidth,left,right,w.host?.sidebars,shell.node.clientWidth,shell.node.clientHeight]);
    const changed=key!==shell.motionKey;
    const before=shell.layoutBefore??captureMotion(shell.node,'.view-group');shell.layoutBefore=undefined;
    const columns=getComputedStyle(shell.node).gridTemplateColumns;
    const animate=changed&&Boolean(shell.motionKey)&&!shell.sidebar.busy&&!this.splitGesture&&!shell.node.hidden;
    if(changed){cancelMotion(shell.node);for(const group of shell.node.querySelectorAll('.view-group'))cancelMotion(group);}
    shell.node.classList.toggle("left-open", left); shell.node.classList.toggle("right-open", right);
    for (const side of ["left", "right"] as const) {
      for (const [name, value] of [[`--${side}-width`, widths[`${side}Width`]], [`--effective-${side}-width`, geometry[`${side}Width`]]] as const) {
        if (shell.node.style.getPropertyValue(name) !== `${value}px`) shell.node.style.setProperty(name, `${value}px`);
      }
      const handle=shell.node.querySelector('[data-sidebar-size="width"][data-side="'+side+'"]')!;
      handle.setAttribute("aria-valuemin", "160"); handle.setAttribute("aria-valuemax", "480"); handle.setAttribute("aria-valuenow", String(geometry[`${side}Width`]));
      const panel=shell.node.querySelector<HTMLElement>(`.${side}-panel`)!;
      panel.inert=!geometry[side];panel.setAttribute('aria-hidden',String(!geometry[side]));
    }
    if(changed){
      const rendered=new Map(shell.sidebar.slots().map(([id,slot])=>[slot.closest<HTMLElement>('[data-panel-zone]')!.dataset.side+':'+slot.closest<HTMLElement>('[data-panel-zone]')!.dataset.panelZone,id]));
      const active=new Set([...rendered.values(),...Object.values(w.host?.groups??{}).map(g=>g.activeViewId)]);
      const closing=new Map<string,{id:string;slot:Element}>();
      for(const [slotKey,id] of shell.renderedSlots??[]){if(!active.has(id)){const [side,zone]=slotKey.split(':');const slot=shell.node.querySelector('.'+side+'-panel [data-panel-zone="'+zone+'"] .component-slot');if(slot)closing.set(slotKey,{id,slot});}}
      shell.closingSlots=closing;shell.renderedSlots=rendered;shell.motionKey=key;
    }
    const centerSize=`${center.clientWidth}:${center.clientHeight}`;
    if(shell.node.dataset.centerSize!==centerSize&&!shell.node.getAnimations().some(a=>a.id==='sd-motion:layout')){shell.node.dataset.centerSize=centerSize;this.paintCenter(shell);}
    if(animate){
      const target=getComputedStyle(shell.node).gridTemplateColumns;
      if(columns!==target)animateMotion(shell.node,[{gridTemplateColumns:columns},{gridTemplateColumns:target}],'layout');
      else for(const group of center.querySelectorAll<HTMLElement>('.view-group')){
        const old=before.get(group),next=group.getBoundingClientRect();
        if(!old){enterMotion(group);continue;}
        const x=old.left-next.left,y=old.top-next.top;
        if(Math.abs(x)+Math.abs(y)+Math.abs(old.width-next.width)+Math.abs(old.height-next.height)>2)
          animateMotion(group,[{width:`${old.width}px`,height:`${old.height}px`,transform:`translate(${x}px,${y}px)`,flex:'0 0 auto'},{width:`${next.width}px`,height:`${next.height}px`,transform:'none',flex:'0 0 auto'}],'layout');
      }
    }
    const placements = new Map<Surface, DOMRect>();
    for (const surface of shell.surfaces.values()) {
      if(surface.mounted && !surface.readOnly && !surface.frame.dataset.stateReady && this.state?.workspaces.some(w=>w.context.workspaceId===surface.view.context.workspaceId)) {
        surface.frame.dataset.stateReady='true';this.post(surface,{type:'surfaceReady'});
      }
      const id = surface.view.id;
      const group=Object.values(w.host?.groups??{}).find(g=>g.activeViewId===id);
      const slot=group?shell.node.querySelector('.view-group[data-group="'+CSS.escape(group.id)+'"] .central-slot'):shell.sidebar.slots().find(([view])=>view===id)?.[1]??[...(shell.closingSlots?.values()??[])].find(v=>v.id===id)?.slot;
      if (slot) placements.set(surface, slot.getBoundingClientRect());
    }
    for (const surface of shell.surfaces.values()) {
      if(this.definitions[surface.view.definitionKey]?.container === "dialog") {
        const modal=surface.node.querySelector<HTMLDialogElement>("dialog")!;
        const visible=this.hostVisible&&!shell.node.hidden&&!shell.node.classList.contains("incoming-component-workspace");
        surface.node.hidden=false;
        if(visible&&!modal.open){modal.showModal();enterMotion(modal);}else if(!visible&&modal.open)modal.close();
        this.setSurfaceVisible(surface,visible);
        if(visible&&surface.activationPending===this.focusEpoch)this.activateSurface(surface);
      if (visible && surface.focusPending === this.focusEpoch) this.focusSurface(surface);
        continue;
      }
      const s = placements.get(surface);
      const closing=[...(shell.closingSlots?.values()??[])].some(v=>v.id===surface.view.id);
      const visible = Boolean(this.hostVisible && s && s.width > 0 && s.height > 0 && !closing && !shell.node.hidden && !shell.node.classList.contains("incoming-component-workspace"));
      if(closing)surface.node.inert=true;else surface.node.inert=this.movingViews.has(surface.view.id)||Boolean(surface.readOnly)||this.closeBlocked.has(surface.view.id);
      surface.node.hidden = !this.hostVisible||!s||s.width<=0||s.height<=0||shell.node.hidden;
      surface.node.style.visibility=shell.node.classList.contains("incoming-component-workspace")?"hidden":"";
      if (s) for (const [key, value] of Object.entries({ left: `${s.left-r.left}px`, top: `${s.top-r.top}px`, width: `${s.width}px`, height: `${s.height}px` })) { if (surface.node.style.getPropertyValue(key) !== value) surface.node.style.setProperty(key, value); }
      if (surface.visible !== visible && visible) void this.refreshSettings(surface);
      this.setSurfaceVisible(surface,visible);
      if(visible&&surface.activationPending===this.focusEpoch)this.activateSurface(surface);
      if (visible && surface.focusPending === this.focusEpoch) this.focusSurface(surface);
    }
    const moving=[shell.node,...center.querySelectorAll('.view-group')].some(node=>node.getAnimations().some(a=>a.id.startsWith('sd-motion:')&&a.playState==='running'));
    if(moving)this.scheduleLayout(shell.workspace.context.workspaceId);
    else if(shell.closingSlots)shell.closingSlots=undefined;
  }
  setHostVisible(visible:boolean) {
    if(this.hostVisible===visible)return;
    this.hostVisible=visible;this.focusEpoch++;this.cancelGestures();this.cancelResize();this.closeMenu();this.closeTabPicker();
    for(const shell of this.shells.values()){
      for(const surface of shell.surfaces.values()){
        surface.focusPending=undefined;
        if(!visible)this.setSurfaceVisible(surface,false);
      }
      this.scheduleLayout(shell.workspace.context.workspaceId);
    }
  }
  canBackground(){return !this.drag.busy&&!this.transfers.length&&!this.pendingMoves.size;}
  async retryLayoutSave() {
    const result=await this.invoke<{persistence:string}>('retryLayoutSave');
    if(result.persistence==='saved'){this.layoutSaveFailed=false;this.notify(tr("components.workbench.layout.saved",{},"工作台布局已保存"));await this.refresh();}
  }
  private tokens() { return themeTokens(); }
  private post(surface: Surface, message: Record<string, unknown>) { surface.frame.contentWindow?.postMessage({ channel: "sodeck-ui-v2", surfaceId: surface.token, ...message }, new URL(surface.frame.src).origin === "null" ? "*" : new URL(surface.frame.src).origin); }
  private broadcast() { for (const s of this.shells.values()) for (const f of s.surfaces.values()) this.post(f, { type: "themeChanged", tokens: this.tokens() }); }
  private async refreshSettings(surface: Surface) {
    const token = surface.token; if (!token || this.disposed) return;
    try { const settings = await this.call("settings_for_surface", {surfaceId: token}); if(surface.token===token && !this.disposed && settings) this.post(surface,{type:"settingsChanged",settings}); }
    catch(error) { if(surface.token===token && !this.disposed)this.surfaceError(surface,tr("components.unable.to.read.component.settings",{},"读取组件设置失败：")+surfaceError(error).message); }
  }
  private current(surface: Surface) {
    return !this.disposed && !surface.released &&
      this.shells.get(surface.view.context.workspaceId)?.surfaces.get(surface.view.id) === surface;
  }

  private listenForChanges() {
    return this.viewListener ??= listen<ViewChange>('component-view-changed', ({payload}) => {
      if (payload.windowId !== this.state?.window.id) return;
      const {surfaceId, viewId, context, revision} = payload;
      const surface = this.shells.get(context.workspaceId)?.surfaces.get(viewId);
      if (!surface?.viewChanged || surface.token !== surfaceId || !surface.mounted || surface.readOnly ||
          !sameContext(surface.view.context, context) || !this.current(surface)) return;
      // Hidden and frozen pages still acknowledge delivery. They read on recovery.
      this.post(surface, {type:'viewChanged', viewId, context, revision});
    }).then(unlisten => {
      if (this.disposed) unlisten();
      else this.stopChanges = unlisten;
    }).catch(error => {
      this.viewListener = undefined;
      throw error;
    });
  }

  private resumeVisibleViews = () => {
    if (!this.hostVisible || this.disposed) return;
    for (const shell of this.shells.values()) for (const s of shell.surfaces.values()) {
      if (s.viewChanged && s.visible && s.mounted && !s.readOnly && s.frame.dataset.stateReady &&
          !this.closeBlocked.has(s.view.id) && !this.movingViews.has(s.view.id)) this.post(s,{type:'resumed'});
    }
  };

  private async attachSurface(surface: Surface) {
    if (!this.current(surface)) return;
    const {id, context, pluginInstanceId} = surface.view;
    const result = await this.invoke<Attachment>('attach', {viewId:id});
    const {surfaceId, view, capabilities} = result;
    if (!this.current(surface) || view.id !== id || view.pluginInstanceId !== pluginInstanceId ||
        !sameContext(view.context, context) || Boolean(result.readOnly) !== Boolean(surface.readOnly)) {
      await this.invoke('detach', {surfaceId}).catch(()=>{});
      if (this.current(surface)) throw new Error(tr('components.original.ui.was.unloaded.input.cannot.be.confirmed'));
      return;
    }
    surface.token = surfaceId;
    surface.viewChanged = capabilities?.viewChanged;
    if (surface.viewChanged) await this.listenForChanges();
    if (!this.current(surface)) return;
    const settings = await this.call('settings_for_surface', {surfaceId});
    if (!this.current(surface)) return;
    this.shared.attach(surfaceId, context, message => this.post(surface, message));
    const workspace = this.shells.get(context.workspaceId)!.workspace;
    this.post(surface, {
      type:'mount', locale:locale(), readOnly:surface.readOnly, capabilities, context, viewId:id,
      viewType:view.definitionKey.split(':')[1], connected:!surface.view.endedTarget && workspace.connected,
      connectionEnded:!!surface.view.endedTarget, workspaceConnected:workspace.connected,
      serverName:surface.view.endedTarget?.name ?? workspace.name,
      data:result.data, tokens:this.tokens(), settings, visible:surface.visible
    });
    surface.frame.dataset.surfaceId = surfaceId;
  }

  private async prepareSurface(surface: Surface) {
    await this.invoke('ready', {surfaceId:surface.token});
    if (!this.current(surface)) return;
    clearTimeout(surface.timeout);
    surface.mounted = true;
    surface.node.removeAttribute('aria-busy');
    this.scheduleLayout(surface.view.context.workspaceId);
    await this.refreshSettings(surface);
    if (!this.current(surface)) return;
    await this.refresh();
    if (!this.current(surface) || !surface.visible) return;
    if (surface.activationPending === this.focusEpoch) this.activateSurface(surface);
    if (surface.focusPending === this.focusEpoch) this.focusSurface(surface);
  }

  private outside = (event: PointerEvent) => { if (this.menu && !this.menu.contains(event.target as Node) && !this.menuAnchor?.contains(event.target as Node)) this.closeMenu(); };
  private message = (event: MessageEvent) => {
    if (!event.data || event.data.channel !== "sodeck-ui-v2") return;
    const surface = [...this.shells.values()].flatMap(s => [...s.surfaces.values()]).find(s => s.frame.contentWindow === event.source);
    if (!surface || !this.current(surface)) return;
    const expectedOrigin = new URL(surface.frame.src).origin;
    if (expectedOrigin !== "null" && event.origin !== expectedOrigin) return;
    const message = event.data;
    if (message.type === "ready") {
      if (surface.initialized) return; surface.initialized = true;
      const id = surface.view.id;
      const job = (this.attaching.get(id) ?? Promise.resolve())
        .then(() => this.attachSurface(surface))
        .catch(error => { if (this.current(surface)) this.surfaceError(surface, String(error)); })
        .finally(() => { if (this.attaching.get(id) === job) this.attaching.delete(id); });
      this.attaching.set(id, job);
      surface.chain = job;
      return;
    }
    if (!surface.token || message.surfaceId !== surface.token) return;
    if (message.type === 'viewChangedAck') {
      const {viewId,context,revision} = message;
      if (surface.viewChanged && surface.mounted && !surface.readOnly && viewId === surface.view.id &&
          context && sameContext(context, surface.view.context) && typeof revision === 'string') {
        // Only the core owns retries and knows which revision is outstanding.
        void this.invoke('viewChangedAck', {surfaceId:surface.token, viewId, context:surface.view.context, revision}).catch(()=>{});
      }
      return;
    }
    if (message.type === "interaction") { if (surface.visible && !surface.readOnly && !this.movingViews.has(surface.view.id)) { if(this.interactedViews.get(surface.view.context.workspaceId)!==surface.view.id)this.activateSurface(surface); void this.invoke("action",{context:surface.view.endedTarget?(this.shells.get(surface.view.context.workspaceId)?.workspace.context??surface.view.context):surface.view.context,action:{op:"focus",viewId:surface.view.id}}).catch(()=>{}); this.focusEpoch++; if(document.activeElement===surface.frame)this.clipboard.retain(surface.token); this.closeMenu(); this.content.dispatchEvent(new Event("surface-interaction")); } return; }
    if (message.type === 'prepared') {
      if (surface.flushable !== undefined) return;
      surface.flushable = message.flush === true;
      surface.acceptsLocalFiles = message.localFiles === true;
      void this.prepareSurface(surface).catch(error => { if (this.current(surface)) this.surfaceError(surface, String(error)); });
      return;
    }
    if (message.type === "flushed" && surface.flushing && surface.flushing.id === message.id) { surface.flushing.done(message.error); return; }
    if (message.type !== "request" || typeof message.id !== "string") return;
    const requestId = message.id;
    if(message.method === 'read'){
      const token=surface.token,context=JSON.stringify(surface.view.context);
      if((surface.readPending??0)>=2){this.post(surface,{type:'response',id:requestId,error:surfaceError(new Error(tr("components.too.many.read.only.page.queries.in.flight",{},"只读页面查询达到在途上限")))});return;}
      surface.readPending=(surface.readPending??0)+1;
      void this.invoke('read',{surfaceId:token,query:message.params??{}})
        .then(data=>{if(surface.token===token && JSON.stringify(surface.view.context)===context)this.post(surface,{type:'response',id:requestId,data});})
        .catch(error=>{if(surface.token===token)this.post(surface,{type:'response',id:requestId,error:surfaceError(error)});})
        .finally(()=>{surface.readPending=Math.max(0,(surface.readPending??1)-1);});
      return;
    }
    if(message.method === 'state'){
      const token=surface.token,context=JSON.stringify(surface.view.context);
      void this.shared.request(token,message.params??{}).then(data=>{if(surface.token===token && JSON.stringify(surface.view.context)===context)this.post(surface,{type:'response',id:requestId,data});})
        .catch(error=>{if(surface.token===token)this.post(surface,{type:'response',id:requestId,error:surfaceError(error)});});
      return;
    }
    if((this.closeBlocked.has(surface.view.id)||this.movingViews.has(surface.view.id))&&!surface.flushing) {
      if(surface.deferred.size>=64&&!surface.deferred.has(requestId))this.post(surface,{type:"response",id:requestId,error:surfaceError(new Error(tr("components.component.request.queue.is.full.retry.after.resolving",{},"组件等待请求已满，请在关闭决定后重试")))});
      else surface.deferred.set(requestId,event);
      return;
    }
    if (message.method === "settings") {
      const params = message.params ?? {};
      const command = params.op === "get" ? "settings_for_surface" : params.op === "applied" ? "settings_applied" : params.op === "save" ? "save_settings_for_surface" : "";
      const {op:_,...input}=params;
      void (command ? this.call(command, {surfaceId:surface.token,input}) : Promise.reject(new Error(tr("components.unknown.settings.operation",{},"未知设置操作"))))
        .then(data=>this.post(surface,{type:"response",id:requestId,data}))
        .catch(error=>this.post(surface,{type:"response",id:requestId,error:surfaceError(error)}));
      return;
    }
    if (message.method === "clipboard") {
      const token=surface.token,context=JSON.stringify(surface.view.context);
      const valid=()=>!this.disposed&&surface.token===token&&surface.visible&&document.hasFocus()&&document.activeElement===surface.frame&&JSON.stringify(surface.view.context)===context;
      void this.clipboard.request(token,message.params??{},valid)
        .then(data=>this.post(surface,{type:"response",id:requestId,data}))
        .catch(error=>this.post(surface,{type:"response",id:requestId,error:surfaceError(error)}));
      return;
    }
    if(message.method === "closeView") {
      void surface.chain.then(()=>this.closeView(surface.view.id))
        .then(data=>this.post(surface,{type:"response",id:requestId,data}))
        .catch(error=>this.post(surface,{type:"response",id:requestId,error:surfaceError(error)}));
      return;
    }
    if(message.method === "closeViews") {
      const ticket = crypto.randomUUID(), ids = message.params?.viewIds;
      this.post(surface, {type:"response",id:requestId,data:{ticket}});
      void (async()=>{
        if(!Array.isArray(ids) || ids.length>64)throw new Error(tr("components.invalid.page.set.to.close",{},"关闭页面集合无效"));
        const shell=this.shells.get(surface.view.context.workspaceId);
        for(const id of ids) {
          const view=shell?.ui.views.find(v=>v.id===id);
          if(!view || view.definitionKey.split(':')[0]!==surface.view.definitionKey.split(':')[0] || id===surface.view.id)throw new Error(tr("components.page.does.not.belong.to.this.plugin.workspace",{},"页面不属于当前插件工作区"));
        }
        return !ids.length||this.requestClose({kind:"views",ids});
      })().then(accepted=>this.post(surface,{type:"viewsClosed",ticket,accepted})).catch(error=>this.post(surface,{type:"viewsClosed",ticket,error:surfaceError(error)}));
      return;
    }
    if(message.method==='event'&&surface.view.endedTarget&&message.params?.action==='createTerminal'){
      const shell=this.shells.get(surface.view.context.workspaceId),target=shell?this.pageTarget(shell):undefined;
      const definition=this.definitions[surface.view.definitionKey], action=this.actions[`${definition.pluginId}:${definition.createActionId}`];
      void (target&&action?.available?this.creation.create(target,action,this.noteUserIntent()):Promise.reject(new Error(tr('connectionChange.newTerminalUnavailable',{},'当前连接无法新建终端')))).then(()=>this.post(surface,{type:'response',id:requestId,data:{status:'completed'}})).catch(error=>this.post(surface,{type:'response',id:requestId,error:surfaceError(error)}));return;
    }
    if (message.method === "data") {
      void this.data.request(surface.token, message.params, data => this.post(surface, {type: "data", data}))
        .then(data => this.post(surface, {type: "response", id: requestId, data}))
        .catch(error => this.post(surface, {type: "response", id: requestId, error: surfaceError(error)}));
      return;
    }
    const requestFocusEpoch = this.focusEpoch;
    const task = async () => {
      try {
        let data: unknown;
        const shell = this.shells.get(surface.view.context.workspaceId)!;
        if (message.method === "openView") { const key = `${this.definitions[surface.view.definitionKey].pluginId}:${message.params.viewType}`; data = await this.perform(shell, { op: "open", key, params: message.params.params, resourceKey: message.params.resourceKey,sourceViewId:surface.view.id,groupId:shell.ui.host?.focusedGroupId }); if (this.focusEpoch === requestFocusEpoch && this.state?.window.activeWorkspace === shell.workspace.context.workspaceId) this.focus(shell,key); }
        else if (message.method === "event") { data = await this.invoke("event", { surfaceId: surface.token, event: message.params }); await this.refresh(); const viewId=(data as {viewId?:string})?.viewId; if(viewId && this.focusEpoch===requestFocusEpoch && this.state?.window.activeWorkspace===shell.workspace.context.workspaceId){const target=shell.surfaces.get(viewId);if(target)this.focusSurface(target,true);} }
        else throw new Error(tr("components.unknown.plugin.ui.bridge.method",{},"未知插件 UI bridge 方法"));
        this.post(surface, { type: "response", id: requestId, data });
      } catch (error) { this.post(surface, { type: "response", id: requestId, error: surfaceError(error) }); }
    };
    surface.chain = surface.chain.then(task, task);
  };
  private surfaceError(s: Surface, message: string) {
    clearTimeout(s.timeout);
    s.node.removeAttribute("aria-busy");
    let error = s.node.querySelector<HTMLElement>(".component-error");
    if (!error) { error = document.createElement("div"); error.className = "component-error"; error.setAttribute("role", "alert"); s.node.append(error); }
    const definition = this.definitions[s.view.definitionKey];
    if (!s.mounted || !definition?.available) this.releaseSurface(s);
    error.innerHTML = `<p>${e(message)}</p>${definition ? `<button data-action="locate-plugin" data-id="${e(definition.pluginId)}">${ht("components.view.plugin",{},"查看插件")}</button><button data-action="plugin-logs" data-id="${e(definition.pluginId)}">${ht("components.view.logs",{},"查看日志")}</button>` : `<button data-action="manage-plugins">${ht("components.open.plugin.management",{},"打开插件管理")}</button>`}`;
    if(definition?.available){const retry=document.createElement('button');retry.textContent=tr("components.retry.display",{},"重试显示");retry.addEventListener('click',()=>{if(this.closeBlocked.has(s.view.id)||s.readOnly)return;const shell=this.shells.get(s.view.context.workspaceId);if(!shell||shell.surfaces.get(s.view.id)!==s)return;this.removeSurface(s);shell.surfaces.delete(s.view.id);this.paint(shell);});error.prepend(retry);}
  }
  private async perform(shell: Shell, action: Record<string, unknown>) {
    if(action.op==='split') {
      if(!this.canSplit(shell,String(action.groupId??shell.ui.host!.focusedGroupId),action.axis as 'x'|'y'))throw new Error(tr("components.not.enough.window.space.enlarge.the.window.to",{},"窗口空间不足，请扩大窗口后再拆分"));
    }
    const focusEpoch=this.focusEpoch;
    const result = await this.invoke<{viewId?:string;windowId?:string}>("action", { context: shell.workspace.context, action: { requestId: crypto.randomUUID(), ...action } });
    await this.refresh();
    if(result?.viewId&&result.windowId&&result.windowId!==this.state?.window.id&&this.focusEpoch===focusEpoch){await this.call("workbench_locate_view",{context:shell.workspace.context,viewId:result.viewId});}
    return result;
  }
  private moveTool(shell:Shell,key:string,side:PanelSide,zone:PanelZone,beforeKey:string|null=null,revision=shell.ui.host!.revision) {
    const pendingKey=`${shell.workspace.context.workspaceId}:tool:${key}`,pending=this.pendingMoves.get(pendingKey);if(pending)return pending;
    const requestId=crypto.randomUUID(),focusEpoch=this.focusEpoch,entry=shell.ui.tools?.find(t=>t.key===key);
    const job=(async()=>{
      let result:ToolResult;
      try{result=await this.invoke<ToolResult>('action',{context:shell.workspace.context,action:{op:'moveTool',requestId,hostId:shell.ui.host!.id,key,side,zone,beforeKey,revision}});}
      catch(error){const receipt=await this.invoke<ToolResult>('moveStatus',{id:requestId}).catch(()=>null);if(!receipt)throw error;result=receipt;}
      await this.refresh();
      if(result.status!=='completed')throw new Error(result.error??tr("components.tool.position.changed.please.retry",{},"工具位置已改变，请重新操作"));
      if(result.persistence==='failed'&&this.layoutSaveFailed)this.notify(tr("components.layout.changed.but.could.not.be.saved.it",{},"布局已调整，但未能保存，重启后可能恢复原位置。可点击状态栏重试保存。"));
      if(this.focusEpoch===focusEpoch&&this.state?.window.activeWorkspace===shell.workspace.context.workspaceId){
        const surface=entry?.active&&entry.viewId?shell.surfaces.get(entry.viewId):undefined;
        if(surface)this.focusSurface(surface,true);else shell.node.querySelector<HTMLElement>(`[data-tool-key="${CSS.escape(key)}"]`)?.focus({preventScroll:true});
      }
    })().finally(()=>this.pendingMoves.delete(pendingKey));
    this.pendingMoves.set(pendingKey,job);return job;
  }
  private toolMenu(shell:Shell,key:string,anchor:HTMLElement,keyboard=false){
    this.cancelGestures();const host=shell.ui.host,location=host&&toolLocation(host,key);if(!host||!location)return;
    const {side,zone}=location,keys=host.sidebars[side][zone].entries.map(e=>e.definitionKey),index=keys.indexOf(key),revision=host.revision;
    const entry=shell.ui.tools?.find(t=>t.key===key);
    this.showMenu(anchor,[...dockLocations.map(l=>({label:tr('sidebar.move.'+l.side+'.'+l.zone),checked:l.side===side&&l.zone===zone,action:()=>this.moveTool(shell,key,l.side,l.zone,null,revision)})),
      {label:tr('components.move.up'),disabled:index<=0,action:()=>this.moveTool(shell,key,side,zone,keys[index-1],revision)},
      {label:tr('components.move.down'),disabled:index<0||index>=keys.length-1,action:()=>this.moveTool(shell,key,side,zone,keys[index+2]??null,revision)},
      ...(entry?[{label:entry.pinned?tr('components.unpin'):tr('components.pin.entry'),separatorBefore:true,action:()=>this.perform(shell,{op:'preference',key,pinned:!entry.pinned})}]:[])
    ],false,undefined,keyboard,anchor,()=>shell.ui.host?.revision===revision);
  }
  private async sidebarAction(shell:Shell,action:Record<string,unknown>){
    const requestId=crypto.randomUUID();let result:ToolResult;
    try{result=await this.invoke<ToolResult>('action',{context:shell.workspace.context,action:{...action,requestId}});}
    catch(error){const receipt=await this.invoke<ToolResult>('moveStatus',{id:requestId}).catch(()=>null);if(!receipt)throw error;result=receipt;}
    await this.refresh();if(result.status!=='completed')throw new Error(result.error??tr('sidebar.changed'));
    if(result.persistence==='failed')this.notify(tr('components.layout.changed.but.could.not.be.saved.it'));
    return result;
  }
  private canSplit(shell:Shell,id:string,axis:'x'|'y') {
    const minimum=centerMinimum(withSplit(shell.ui.host!.center,id,axis));
    const rails=['left','right'].reduce((width,side)=>width+shell.node.querySelector(`.${side}-rail`)!.getBoundingClientRect().width,0),center=shell.node.querySelector<HTMLElement>('.workbench-center')!;
    return minimum.width<=shell.node.clientWidth-rails&&minimum.height<=center.clientHeight;
  }
  private async action(id: string, action: string, key: string, anchor: HTMLElement, keyboard = false) {
    const shell = this.shells.get(id);
    if (!shell) return;
    const focusEpoch = this.focusEpoch;
    const groupId=anchor.closest<HTMLElement>("[data-group]")?.dataset.group;
    if(action==="hidden-groups"){this.hiddenGroupsMenu(shell,anchor,keyboard);return;}
    if (["toggle", "locate"].includes(action) && !this.definitions[key]?.available) { this.notify(tr("components.component.unavailable.check.application.status",{},"组件不可用，请查看应用状态")); return; }
    if(action==='unavailable'){if(this.onPluginRequested)this.onPluginRequested(this.definitions[key]?.pluginId);else this.notify(tr('sidebar.unavailable'));return;}
    if(['toggle','locate','collapse'].includes(action)){
      const location=shell.ui.host&&toolLocation(shell.ui.host,key);if(!location)return;
      const previous=this.interactedViews.get(id),hiddenView=shell.sidebar.requested(location);
      const hide=action==='collapse'||action==='toggle'&&shell.sidebar.visible(location)&&!!shell.sidebar.requested(location)&&shell.ui.host!.sidebars[location.side][location.zone].expandedKey===key;
      if(!hide)shell.sidebar.prefer(location);
      await this.sidebarAction(shell,{op:hide?'hideSidebarTool':'showSidebarTool',key,...location,hostId:shell.ui.host!.id,revision:shell.ui.host!.revision});
      if(this.focusEpoch===focusEpoch&&this.state?.window.activeWorkspace===id){if(!hide)this.focus(shell,key);else if(!keyboard){if(previous===hiddenView)this.focusCurrent();else if(previous){const surface=shell.surfaces.get(previous);if(surface?.visible)this.focusSurface(surface);}}else anchor.focus({preventScroll:true});}return;
    }
    if (action === "pages") { if(groupId)this.pagesPicker(shell,groupId,anchor);return; }
    if (action === "select") { const target=this.pageTarget(shell,key);if(target)await this.selectPage(target,key,'content');return; }
    if (action === "close") { const target=this.pageTarget(shell,key);if(target)await this.closePageTab(target,key);return; }
    if(action==='more'){
      const tools=[...(shell.ui.tools??[])];const rank=(entry:ToolEntry)=>{const l=entry.location;if(!l)return 8;if(l.hostId!==shell.ui.host?.id)return 7;if(l.side===key)return l.zone==='bottom'?1:0;if(l.side)return l.zone==='bottom'?3:2;return 6;};tools.sort((a,b)=>rank(a)-rank(b)||(a.location?.order??0)-(b.location?.order??0));
      this.showMenu(anchor,tools.map(entry=>{
        const d=this.definitions[entry.key],l=entry.location,local=l?.hostId===shell.ui.host?.id;
        const position=!l?tr('components.not.open'):!local?tr('components.other.window'):l.side?tr('sidebar.location.'+l.side+'.'+l.zone)+' · '+(entry.active?tr('components.expand'):tr('components.collapse')):tr('components.main.area');
        return {label:(d?.title??entry.key)+' · '+position+(!entry.available?' · '+tr('sidebar.unavailable'):''),action:async()=>{
          if(!entry.available){if(this.onPluginRequested)this.onPluginRequested(d?.pluginId);else this.notify(tr('sidebar.unavailable'));return;}
          if(local&&l?.side&&l.zone)shell.sidebar.prefer({side:l.side,zone:l.zone});
          await this.perform(shell,{op:'open',key:entry.key});if(local)this.focus(shell,entry.key);
        },extra:entry.available&&local&&l?.side?{label:entry.pinned?tr('components.unpin'):tr('components.pin.entry'),action:()=>this.perform(shell,{op:'preference',key:entry.key,pinned:!entry.pinned})}:undefined};
      }),true,undefined,keyboard);return;
    }

    if (action === "create") {
      const host=shell.ui.host;
      if(host&&groupId)await this.createPage({context:shell.workspace.context,hostId:host.id,groupId});
    }
  }
  private async finishAction(result: ActionResult, focusEpoch?: number) {
    const id=result.context.workspaceId;
    await this.refresh();
    if(result.error)this.notify(`${result.error}${result.viewId?tr("components.page.created",{},"；页面已创建"):''}`);
    const shell=this.shells.get(id),surface=result.viewId? shell?.surfaces.get(result.viewId):undefined;
    if(surface && focusEpoch!==undefined && this.focusEpoch===focusEpoch && this.state?.window.activeWorkspace===id){
      if(shell)this.revealView(shell,result.viewId!);
      this.focusSurface(surface,true);
    }
  }
  private pageTarget(shell:Shell,viewId?:string):TabTarget|undefined {
    const host=shell.ui.host;if(!host)return;
    const groupId=viewId?Object.values(host.groups).find(g=>g.viewIds.includes(viewId))?.id:host.zoomGroupId??host.focusedGroupId;
    return groupId?{context:shell.workspace.context,hostId:host.id,groupId}:undefined;
  }
  private targetShell(target:TabTarget){
    const shell=this.shells.get(target.context.workspaceId);
    if(!shell||!sameContext(shell.workspace.context,target.context)||shell.ui.host?.id!==target.hostId||!shell.ui.host.groups[target.groupId])return;
    return shell;
  }
  createState(target:TabTarget){
    const shell=this.targetShell(target),pending=this.creation.state(target),action=this.defaultAction;
    const reason=!shell?tr("components.workbench.changed",{},"工作台已变化"):!shell.workspace.connected?tr("components.disconnected",{},"连接已断开"):!action?.available?action?.reason||tr("components.no.default.action.selected",{},"未设置默认行为"):pending?pending.submitting?tr("components.creating",{},"正在创建…"):tr("components.result.not.yet.confirmed",{},"结果尚未确认"):this.targetBlocked(shell,target)?tr("components.workbench.is.closing.or.transferring",{},"工作台正在关闭或交接"):'';
    return {busy:!!pending?.submitting,enabled:!reason,title:action?.title||tr("components.new.page",{},"新建页面"),reason};
  }
  private targetBlocked(shell:Shell,target:TabTarget){return this.transfers.some(t=>t.workspaceId===target.context.workspaceId)||shell.ui.host!.groups[target.groupId].viewIds.some(id=>this.closeBlocked.has(id)||this.movingViews.has(id));}
  noteUserIntent(){this.focusEpoch++;this.clipboard.retain();return this.focusEpoch;}
  get userIntent(){return this.focusEpoch;}
  async selectPage(target:TabTarget,viewId:string,focus:'content'|'tab'){
    const shell=this.targetShell(target);if(!shell||!shell.ui.host!.groups[target.groupId].viewIds.includes(viewId)||this.targetBlocked(shell,target))return;
    this.noteUserIntent();const epoch=this.focusEpoch;
    await this.perform(shell,{op:'select',viewId,expectedTabTarget:target});
    if(this.disposed||this.focusEpoch!==epoch||this.state?.window.activeWorkspace!==target.context.workspaceId)return;
    this.revealView(shell,viewId);const surface=shell.surfaces.get(viewId);
    if(focus==='content'){if(surface)this.focusSurface(surface,true);}
    else{if(surface)this.activateSurface(surface);shell.node.querySelector<HTMLElement>(`[data-view="${CSS.escape(viewId)}"] [role="tab"]`)?.focus({preventScroll:true});}
  }
  async createPage(target:TabTarget,expectedActionKey?:string){
    if(!this.hostVisible||!this.createState(target).enabled||!this.defaultAction||expectedActionKey&&this.defaultAction.key!==expectedActionKey)return;
    this.noteUserIntent();await this.creation.create(target,this.defaultAction,this.focusEpoch);
  }
  focusCurrent(){const shell=this.shells.get(this.state?.window.activeWorkspace??'');if(!shell)return;const target=this.pageTarget(shell);const viewId=target?shell.ui.host?.groups[target.groupId].activeViewId:undefined;const surface=viewId?shell.surfaces.get(viewId):undefined;if(surface&&!surface.readOnly&&!this.closeBlocked.has(viewId!))this.focusSurface(surface);}
  navigation():PageNavigation {
    const liveIds=[...this.shells.values()].flatMap(s=>s.ui.views.map(v=>v.id));
    const shell=this.shells.get(this.state?.window.activeWorkspace??''),target=shell?this.pageTarget(shell):undefined;
    if(!shell||!target)return {pages:[],liveIds};
    const group=shell.ui.host!.groups[target.groupId],blocked=this.targetBlocked(shell,target),create=this.createState(target);
    return {target,liveIds,pages:group.viewIds.flatMap(id=>{const view=shell.ui.views.find(v=>v.id===id);return view?[{id,title:view.title,detail:[view.resourceKey,view.error,view.dirty?tr("components.unsaved",{},"未保存"):''].filter(Boolean).join(' · '),selected:group.activeViewId===id,enabled:!blocked,action:{kind:'page' as const,target,viewId:id}}]:[];}),create:{...create,action:{kind:'create',target,actionKey:this.defaultAction?.key??''}}};
  }
  private async command(args:Record<string,unknown>):Promise<ActionResult> {
    const reply=await this.invoke<{result?:ActionResult;error?:{code:string;message:string}}>('command',args);
    if(reply.error)throw Object.assign(new Error(reply.error.message),{code:reply.error.code});
    const result=reply.result!;
    if(typeof result.error==='object')result.error=(result.error as {message?:string})?.message;
    return result;
  }
  private focus(shell: Shell, key?: string) {
    const selected = shell.ui.views.find(v => v.definitionKey === key && (this.definitions[v.definitionKey]?.container === "dialog" || [...(shell.ui.host?dockLocations.map(l=>activeTool(shell.ui.host!,l)):[]),shell.ui.editor].includes(v.id)));
    if (selected) { const surface = shell.surfaces.get(selected.id); if (surface) this.focusSurface(surface,true); }
    else shell.node.querySelector<HTMLElement>(`[data-key="${CSS.escape(key ?? "")}"]`)?.focus();
  }
  private activateSurface(surface:Surface) {
    this.interactedViews.set(surface.view.context.workspaceId,surface.view.id);
    if(surface.activationEpoch===this.focusEpoch)return;
    if(!surface.mounted||!surface.visible||surface.readOnly){surface.activationPending=this.focusEpoch;return;}
    surface.activationEpoch=this.focusEpoch;surface.activationPending=undefined;this.post(surface,{type:'activated'});
  }
  private focusSurface(surface: Surface,user=false) { if(user)this.activateSurface(surface);else this.interactedViews.set(surface.view.context.workspaceId,surface.view.id); if(!this.hostVisible){surface.focusPending=undefined;return;} const shell=this.shells.get(surface.view.context.workspaceId);if(shell)this.revealView(shell,surface.view.id); if (!surface.mounted || !surface.visible) { surface.focusPending = this.focusEpoch; return; } surface.focusPending = undefined; surface.frame.focus(); this.post(surface, { type: "focus" });void this.invoke("action",{context:surface.view.context,action:{op:"focus",viewId:surface.view.id}}).catch(()=>{}); }
  private showMenu(anchor: HTMLElement, entries: MenuEntry[], searchable = false, detail?: string, keyboard = false, reference:MenuReference=anchor,valid:()=>boolean=()=>true) {
    if (this.menu && this.menuAnchor === anchor && reference===anchor) { this.closeMenu(); return; }
    this.closeMenu(); const node = document.createElement("div"); node.className = "workspace-menu component-menu sd-menu"; node.tabIndex = -1;
    node.setAttribute("role", "menu");
    if (detail) { const text=document.createElement("p");text.textContent=detail;node.append(text); }
    if (searchable) { const input = document.createElement("input"); input.placeholder = tr("components.find.component.or.page",{},"查找组件或页面"); input.setAttribute("aria-label", tr("components.find.component.or.page",{},"查找组件或页面")); input.addEventListener("input", () => { node.querySelectorAll<HTMLElement>(".component-menu-row").forEach(r => r.hidden = !r.textContent!.toLowerCase().includes(input.value.toLowerCase())); void this.menuPosition?.update(); }); node.append(input); }
    const list = document.createElement("div"); list.className = "component-menu-list sd-menu-list"; node.append(list);
    for (const item of entries) { if (item.separatorBefore) list.append(document.createElement("hr")); const row = document.createElement("div"); row.className = "component-menu-row"; for (const entry of [item, item.extra].filter(Boolean) as MenuEntry[]) { const b = document.createElement("button"); b.setAttribute("role", entry.checked === undefined ? "menuitem" : "menuitemcheckbox"); if (entry.checked !== undefined) { b.setAttribute("aria-checked", String(entry.checked)); b.classList.add("menu-check"); } b.textContent = entry.label; b.disabled = entry.disabled === true; b.addEventListener("click", () => { const accepted=valid();this.closeMenu();if(accepted)void this.run(entry.action); }); row.append(b); } list.append(row); }
    if (!entries.length) { const text = document.createElement("p"); text.textContent = tr("components.no.components.available",{},"暂无可用组件"); node.append(text); }
    node.addEventListener("keydown", event => {
      if(event.key==='Tab'){event.preventDefault();this.closeMenu();anchor.focus({preventScroll:true});return;}
      if (event.key === "Escape") { event.preventDefault(); this.closeMenu(); if (anchor.isConnected) anchor.focus({ preventScroll: true }); else this.content.querySelector<HTMLElement>(".server-workbench:not([hidden]) .workbench-rail button")?.focus(); return; }
      if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key) || (event.target instanceof HTMLInputElement && !["ArrowDown", "ArrowUp"].includes(event.key))) return;
      event.preventDefault(); const buttons = [...node.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")].filter(b => !b.closest("[hidden]")); const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
      buttons[event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : index < 0 ? (event.key === "ArrowUp" ? buttons.length - 1 : 0) : (index + (event.key === "ArrowUp" ? -1 : 1) + buttons.length) % buttons.length]?.focus();
    });
    document.body.append(node); this.menu = node; this.menuAnchor = anchor;
    this.menuPosition = attachMenuPosition(node, reference, { isValid: () => this.menu === node&&valid(), onInvalid: () => { if (this.menu === node) this.closeMenu(); } });
    void this.menuPosition.ready.then(ready => { if (ready && this.menu === node) (searchable ? node.querySelector<HTMLElement>("input") : keyboard ? node.querySelector<HTMLElement>("button:not(:disabled)") : node)?.focus({ preventScroll: true }); });
  }
  closeTabPicker() { this.picker?.dispose(); }
  private closeMenu() { this.closeTabPicker(); this.menuPosition?.dispose(); this.menuPosition = undefined; this.menu?.remove(); this.menu = undefined; this.menuAnchor = undefined; }
  private closeBlocked = new Set<string>();
  private flushing?: Promise<void>;
  async flush(ids?: string[],freeze=false) {
    if(this.flushing)await this.flushing;
    const surfaces = [...this.shells.values()].flatMap(s => [...s.surfaces.values()]).filter(s=>!ids||ids.includes(s.view.id));
    const identities=new Map(surfaces.map(s=>[s,s.token]));
    if(freeze)for(const surface of surfaces)if(surface.token)this.clipboard.discard(surface.token);
    const deadline=Date.now()+45000;
    const job=(async()=>{
      await Promise.all(surfaces.filter(s => s.flushable && s.token).map(s => new Promise<void>((resolve,reject) => {
        const id=crypto.randomUUID(), timer=setTimeout(() => {s.flushing=undefined;reject(new Error(tr("components.draft.synchronization.timed.out.resolve.it.or.explicitly",{},"草稿同步超时，请返回处理或明确放弃")));}, Math.max(1,deadline-Date.now()));
        s.flushing={id,done:error=>{clearTimeout(timer);s.flushing=undefined;error?reject(new Error(error)):resolve();}};
        this.resumeRequests(s);
        this.post(s,{type:"flush",id,freeze});
      })));
      let timer:ReturnType<typeof setTimeout>|undefined;
      try{await Promise.race([Promise.all(surfaces.map(f => f.chain)),new Promise((_,reject)=>{timer=setTimeout(()=>reject(new Error(tr("components.component.input.result.is.not.yet.confirmed",{},"组件输入结果尚未确认"))),Math.max(1,deadline-Date.now()));})]);}
      finally{clearTimeout(timer);}
      if(this.disposed||surfaces.some(s=>!s.mounted||s.token!==identities.get(s)))throw new Error(tr("components.some.component.uis.are.not.ready.input.cannot",{},"部分组件界面尚未就绪，无法确认输入"));
    })();
    this.flushing=job;
    try{await job;return surfaces.flatMap(s=>s.token?[s.token]:[]);}finally{for(const surface of surfaces)surface.flushing?.done(tr("components.input.synchronization.ended",{},"输入同步已结束"));if(this.flushing===job)this.flushing=undefined;}
  }
  hostTabTarget(workspaceId:string):HostTabTarget|undefined {
    const shell=this.shells.get(workspaceId);
    if(!shell?.ui.host||this.transfers.some(t=>t.workspaceId===workspaceId)||[...this.pendingMoves.keys()].some(key=>key.startsWith(workspaceId+':')))return;
    return {context:{...shell.workspace.context},hostId:shell.ui.host.id};
  }
  private canClosePageTab(target:TabTarget,id:string) {
    const shell=this.targetShell(target);
    return !!shell&&!this.disposed&&this.hostVisible&&!shell.node.hidden
      &&shell.ui.host!.groups[target.groupId].viewIds.includes(id)
      &&!this.closingTabs.has(id)&&!this.closeBlocked.has(id)&&!this.movingViews.has(id)
      &&!this.transfers.some(t=>t.workspaceId===target.context.workspaceId)
      &&![...this.pendingMoves.keys()].some(key=>key.startsWith(target.context.workspaceId+':'))
      &&!this.drag.busy&&!this.splitGesture&&!document.querySelector('dialog[open], #overlay:not([hidden]), .modal-backdrop:not([hidden])');
  }
  private async closePageTab(target:TabTarget,id:string) {
    if(!this.canClosePageTab(target,id))return;
    const shell=this.targetShell(target)!,view=shell.ui.views.find(v=>v.id===id);
    if(!view)return;
    const focused=document.activeElement,epoch=this.focusEpoch;
    const ownedFocus=!!focused&&(shell.surfaces.get(id)?.node.contains(focused)||!!shell.node.querySelector(`[data-view="${CSS.escape(id)}"]`)?.contains(focused));
    this.closingTabs.add(id);this.closeMenu();this.paint(shell);
    try {
      if(this.definitions[view.definitionKey]?.container==='sidebar')await this.perform(shell,{op:'hideTool',viewId:id,groupId:target.groupId,expectedTabTarget:target});
      else await this.requestClose({kind:'views',ids:[id]},{kind:'page',target});
    } finally {
      this.closingTabs.delete(id);
      if(!this.disposed&&this.shells.get(target.context.workspaceId)===shell){
        this.paint(shell);
        if(ownedFocus&&epoch===this.focusEpoch&&!document.querySelector('dialog[open]')&&(!focused?.isConnected||shell.surfaces.get(id)?.visible===false)){
          const group=shell.ui.host?.groups[target.groupId]??shell.ui.host?.groups[shell.ui.host.focusedGroupId];
          if(group?.activeViewId)shell.node.querySelector<HTMLElement>(`[data-view="${CSS.escape(group.activeViewId)}"] [role="tab"]`)?.focus({preventScroll:true});
          else shell.node.querySelector<HTMLElement>(`[data-group="${CSS.escape(group?.id??'')}"] [data-component-action="create"]`)?.focus({preventScroll:true});
        }
      }
    }
  }
  private closeView(viewId: string) {
    return this.requestClose({kind:'views',ids:[viewId]});
  }
  setCloseBlocked(ids:string[]) {
    if(ids.length){void this.drag.cancel();this.closeTabPicker();}
    const previous=this.closeBlocked;this.closeBlocked=new Set(ids);
    for(const shell of this.shells.values()) {
      const blocked=shell.ui.views.some(v=>this.closeBlocked.has(v.id));shell.node.inert=false;
      for(const surface of shell.surfaces.values()) {const modal=surface.node.querySelector<HTMLDialogElement>("dialog");const frozen=this.closeBlocked.has(surface.view.id);surface.node.inert=frozen||this.movingViews.has(surface.view.id)||Boolean(surface.readOnly);if(modal)modal.inert=frozen;if(!frozen){if(previous.has(surface.view.id))this.post(surface,{type:"transferCancelled"});this.resumeRequests(surface);}}
    }
  }
  private resumeRequests(surface:Surface) {
    const waiting=[...surface.deferred.values()];surface.deferred.clear();
    for(const event of waiting)this.message(event);
  }
  private async run(action: () => Promise<unknown>) { try { await action(); } catch (error) { this.notify(String(error)); } }
  private releaseSurface(s: Surface) {
    if (s.released) return;
    s.released = true;
    s.mounted = false;
    clearTimeout(s.timeout);
    s.deferred.clear();
    s.flushing?.done(tr('components.original.ui.was.unloaded.input.cannot.be.confirmed',{},'原有界面已卸载，输入无法确认'));
    const surfaceId = s.token;
    if (!surfaceId) return;
    this.post(s,{type:'unmount'});
    s.token = undefined;
    this.clipboard.discard(surfaceId);
    this.shared.detach(surfaceId);
    this.data.detach(surfaceId);
    void this.invoke('detach',{surfaceId}).catch(()=>{});
  }
  private removeSurface(s: Surface) { this.releaseSurface(s); s.node.remove(); }
  private destroy(shell: Shell) { if(this.drag.source?.workspaceId===shell.workspace.context.workspaceId)void this.drag.cancel();shell.sidebar.dispose();shell.region.dispose(); for(const saved of shell.tabStrips?.values()??[])saved.strip?.dispose(); if (shell.layoutFrame !== undefined) cancelAnimationFrame(shell.layoutFrame); shell.observer.disconnect(); for (const f of shell.surfaces.values()) this.removeSurface(f); shell.node.remove(); }
  dispose() { this.tabClose.dispose();this.content.removeEventListener("contextmenu",this.toolMenuEvent);this.content.removeEventListener("keydown",this.toolMenuEvent);this.cancelGestures();window.removeEventListener("blur",this.cancelGestures);this.surfaceLayer.remove(); this.creation.dispose(); this.shared.dispose();this.content.removeEventListener("pointerdown",this.dragDown);document.removeEventListener("keydown",this.layoutKey); this.settingsListener?.();this.locateListener?.();this.stopChanges?.();this.stopFocus?.(); this.fileDrop.dispose(); this.disposed = true; this.closeMenu(); window.removeEventListener("message", this.message); document.removeEventListener("pointerdown", this.outside); document.removeEventListener("pointerdown", this.interaction, true); document.removeEventListener("keydown", this.interaction, true); this.themeUnsubscribe?.();this.localeUnsubscribe?.(); for (const shell of this.shells.values()) this.destroy(shell); }
}
