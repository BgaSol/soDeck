import {updateDOM, withLanguageUpdate} from './dom-update';
import {t,ht,subscribeLocale} from './localization.ts';
import { ConnectionPrompts } from "./connection-prompts";
import { invoke } from "@tauri-apps/api/core";
import { escape as e } from "./ui";
import type { Context } from "./workspaces";
import {DisconnectionDialog} from "./connection-disconnection";
import {canControlAttempt, connectionSummary, type DisconnectionSummary} from "./connection-presentation";
export {connectionSummary} from "./connection-presentation";

type Question = { kind: "credentials"; id: string; nodeIndex: number; name: string; endpoint: string; authentication: string; username: string; privateKeyPath: string | null; message: string | null; remember: boolean }
  | { kind: "hostKey"; id: string; nodeIndex: number; name: string; endpoint: string; algorithm: string; fingerprint: string; previousFingerprint: string | null }
  | { kind: "targetChange"; id: string; previousEndpoint: string; endpoint: string };
export interface ConnectionView { configurationOperationId?:string;
  lastDisconnection?:DisconnectionSummary|null;
  attemptId: string; serverId: string; windowId: string; state: string; stage: string; nodeIndex: number; nodeCount: number; endpoint: string;
  question: Question | null; context: Context | null; error: { code: string; stage: string; message: string } | null; sentBytes: string; receivedBytes: string;
}
type Call = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
interface Navigation { begin: () => number; accept: (context:Context, revision:number) => Promise<void> }
export class ConnectionsUi {
  private events=new AbortController();
  private disconnection:DisconnectionDialog;
  private stopLocale=subscribeLocale(()=>withLanguageUpdate(()=>{this.progress.setAttribute('aria-label',t('connections.connection.progress'));this.apply(this.views);this.prompts.repaint();}));
  views: ConnectionView[] = [];
  private refreshing?: Promise<void>;
  private again = false;
  private prompts: ConnectionPrompts;
  private starting = new Set<string>();
  private navigation?: Navigation;
  private intents = new Map<string, {revision:number;attemptId?:string}>();
  setNavigation(navigation:Navigation) {this.navigation=navigation;}
  private progress = document.createElement("div");
  constructor(private windowId: string, private update: (views: ConnectionView[]) => void, private notify: (text: string) => void, private call: Call = invoke) {
    this.disconnection=new DisconnectionDialog(call,context=>this.connect(context.serverId,context),notify);
    this.prompts = new ConnectionPrompts({
      call, notify,
      beforeOpen: () => this.disconnection.close(),
      refresh: () => this.refresh(),
      reschedule: () => this.showPending(),
      answered: (attemptId, result) => {
        // A command also returns unrelated attempts. Only the answered one can supersede our snapshot.
        const next = result.find(v => v.attemptId === attemptId);
        if (this.refreshing) this.again = true;
        this.apply(this.views.flatMap(v => v.attemptId !== attemptId ? [v] : next ? [next] : []));
      },
    });
    this.progress.className = "connection-progress sd-notice";
    this.progress.setAttribute("role", "status"); this.progress.setAttribute("aria-label", t("connections.connection.progress",{},"连接进度"));
    this.progress.hidden = true; document.body.append(this.progress);
    document.addEventListener("dblclick", event => {
      if ((event.target as Element).closest('.catalog-page')) return;
      const row = (event.target as Element).closest<HTMLButtonElement>("[data-connect-server-on-double-click]");
      const server = row && !row.disabled ? row.dataset.connectServerOnDoubleClick : undefined;
      if (server) void this.connect(server).catch(error => notify(String(error)));
    },{signal:this.events.signal});
    document.addEventListener("click", event => {
      if ((event.target as Element).closest('.catalog-page')) return;
      const b = (event.target as Element).closest<HTMLElement>("[data-connect-server],[data-connection-cancel],[data-connection-prompt],[data-disconnect-context],[data-reconnect-server],[data-connection-reason]");
      if (b) void this.action(b).catch(error => notify(String(error)));
    },{signal:this.events.signal});
  }
  async refresh(): Promise<void> {
    if(this.events.signal.aborted)return;
    if (this.refreshing) { this.again = true; return this.refreshing; }
    this.refreshing = (async () => {
      do {
        this.again = false;
        const previous = this.views;
        const snapshot = await this.call<ConnectionView[]>("connection", {command: {op: "snapshot"}});
        // An answer may have already advanced the active question during this read.
        if (this.views === previous) this.apply(snapshot);
      } while (this.again);
    })().finally(() => { this.refreshing = undefined; });
    return this.refreshing;
  }
  private async send(command: Record<string, unknown>) {
    // Query again after the command so a racing progress event cannot leave stale state.
    await this.call<ConnectionView[]>("connection", { command }); await this.refresh();
  }
  async connect(serverId: string,expectedContext?:Context) {
    if (this.starting.has(serverId)) return;
    this.starting.add(serverId);
    const intent={revision:this.navigation?.begin()??0,attemptId:undefined as string|undefined};
    this.intents.set(serverId,intent);
    try {
      // If the user selected a busy row, never convert a late join into a new connection.
      const selected = this.views.find(v => v.serverId === serverId && v.state === "connecting");
      if (!selected) await this.refresh();
      const v = selected ?? this.views.find(v => v.serverId === serverId);
      if (!expectedContext && v?.state === "connecting") {
        await this.call("connection", {command: {op: "join", serverId, attemptId: v.attemptId}});
        intent.attemptId = v.attemptId;
      } else if (!expectedContext && v?.state === "connected") {
        intent.attemptId = v.attemptId;
      } else {
        const result=await this.call<ConnectionView[]>("connection",{command:{op:'start',serverId,...(expectedContext?{expectedContext}:{})}});
        intent.attemptId=result.find(v=>v.serverId===serverId)?.attemptId;
      }
      await this.refresh();
      this.acceptIntents();
    } catch(error) {if(this.intents.get(serverId)===intent)this.intents.delete(serverId);throw error;
    } finally { this.starting.delete(serverId); }
  }
  async cancelAttempt(attemptId:string){await this.send({op:'cancel',attemptId});}
  async continueAttempt(attemptId: string, questionId: string) {
    await this.refresh();
    if (this.events.signal.aborted) return;
    const view = this.views.find(v => canControlAttempt(v, this.windowId) && v.attemptId === attemptId);
    if (!view?.question || view.question.id !== questionId) {
      throw new Error(t("connections.connection.question.changed.reopen.it"));
    }
    this.prompts.resume(attemptId, view.question);
    this.showPending();
  }
  async focusWorkspace(serverId:string,attemptId:string){
    const revision=this.navigation?.begin()??0;await this.refresh();
    const view=this.views.find(v=>v.serverId===serverId&&v.attemptId===attemptId&&v.state==='connected');
    if(!view?.context)throw new Error(t("connections.workspace.connection.changed.please.choose.again",{},"工作区连接已变化，请重新选择"));
    if(this.navigation)await this.navigation.accept(view.context,revision);
    else await this.call('connection',{command:{op:'focus',context:view.context}});
  }
  private acceptIntents() {
    for(const [id,intent] of this.intents) {
      const v=this.views.find(v=>v.serverId===id&&v.attemptId===intent.attemptId);
      if(!v)continue;
      if(v.state==='failed'||v.state==='cancelled')this.intents.delete(id);
      if(v.state!=='connected'||!v.context)continue;
      this.intents.delete(id);
      const accepted=this.navigation?this.navigation.accept(v.context,intent.revision):this.call('connection',{command:{op:'focus',context:v.context}});
      void accepted.catch(error=>this.notify(String(error)));
    }
  }
  private apply(views: ConnectionView[]) {
    if(this.events.signal.aborted)return;
    const previous = this.views;
    this.views = views; this.disconnection.apply(views); this.update(views);
    this.showPending();
    for (const v of views) {
      const old = previous.find(old => old.attemptId === v.attemptId);
      if (old?.state === "connecting" && old.windowId === this.windowId) {
        if (v.state === "failed"&&!v.configurationOperationId) this.notify(v.error?.message ?? t("connections.connection.failed.please.retry",{},"连接失败，请重试"));
      }
    }
    this.acceptIntents();
  }
  private showPending() {
    const pending = this.views.filter(v => canControlAttempt(v, this.windowId));
    this.prompts.apply(pending);
    updateDOM(this.progress, pending.map(v => {
      const attempt = e(v.attemptId);
      const retry = v.question && this.prompts.needsRetry(v.question.id)
        ? `<button class="sd-quiet" data-connection-prompt="${attempt}" data-question-id="${e(v.question.id)}">${ht("server.actions.continue.confirmation")}</button>` : "";
      return `<div data-dom-key="attempt:${attempt}" data-motion="item">
        <span>${e(v.endpoint)} · ${e(connectionSummary(v))}</span>${retry}
        <button class="sd-quiet" data-connection-cancel="${attempt}">${ht("connections.cancel.connection")}</button>
      </div>`;
    }).join(""));
    this.progress.hidden = !pending.length;
  }
  private async action(b: HTMLElement) {
    const server = b.dataset.connectServer ?? b.dataset.reconnectServer;
    if (server) {
      await this.connect(server,b.dataset.reconnectContext?JSON.parse(b.dataset.reconnectContext):undefined);
    } else if(b.dataset.connectionReason) await this.showDisconnection(JSON.parse(b.dataset.connectionReason));
    else if (b.dataset.connectionCancel) await this.send({ op: "cancel", attemptId: b.dataset.connectionCancel });
    else if (b.dataset.connectionPrompt && b.dataset.questionId) await this.continueAttempt(b.dataset.connectionPrompt, b.dataset.questionId);
    else if (b.dataset.disconnectContext) await this.send({ op: "disconnect", context: JSON.parse(b.dataset.disconnectContext) });
  }
  async showDisconnection(context:Context){await this.disconnection.open(context);}
  dispose() {
    this.again = false;
    this.events.abort();
    this.stopLocale();
    this.prompts.dispose();
    this.disconnection.dispose();
    this.progress.remove();
    this.intents.clear();
  }
}
