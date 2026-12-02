import {withLanguageUpdate} from './dom-update';
import {t,ht,subscribeLocale} from './localization.ts';
import { updateDOM } from './dom-update';
import { enterMotion, exitMotion } from './motion.js';
import { invoke } from "@tauri-apps/api/core";
import {chooseLocalPath} from "./desktop";
import { escape as e } from "./ui";
import type { Context } from "./workspaces";

type Question = { kind: "credentials"; id: string; nodeIndex: number; name: string; endpoint: string; authentication: string; username: string; privateKeyPath: string | null; message: string | null; remember: boolean }
  | { kind: "hostKey"; id: string; nodeIndex: number; name: string; endpoint: string; algorithm: string; fingerprint: string; previousFingerprint: string | null }
  | { kind: "targetChange"; id: string; previousEndpoint: string; endpoint: string };
export interface ConnectionView {
  attemptId: string; serverId: string; windowId: string; state: string; stage: string; nodeIndex: number; nodeCount: number; endpoint: string;
  question: Question | null; context: Context | null; error: { code: string; stage: string; message: string } | null; sentBytes: string; receivedBytes: string;
}
const stages: Record<string, string> = { get preparing(){return t("connections.preparing.connection.details",{},"准备连接资料");}, get credentials(){return t("connections.waiting.for.credentials",{},"补充连接凭据");}, get dns(){return t("connections.resolving.first.hop.address",{},"解析第一站地址");}, get tcp(){return t("connections.connecting.to.first.hop",{},"访问第一站");}, get sshHandshake(){return t("connections.ssh.handshake.and.host.verification",{},"SSH 握手与主机检查");}, get authentication(){return t("connections.ssh.authentication",{},"SSH 认证");}, get privateKey(){return t("connections.reading.private.key",{},"读取私钥");}, get sshTunnel(){return t("connections.opening.ssh.tunnel",{},"建立 SSH 隧道");}, get socks5(){return t("connections.connecting.to.next.hop.through.socks5",{},"通过 SOCKS5 访问下一站");}, get connected(){return t("connections.connected",{},"已连接");} };
export function connectionSummary(v: ConnectionView) {
  const node = v.nodeCount > 0 ? t("connections.hop",{value0:(v.nodeIndex + 1),value1:(v.nodeCount)},"第 {value0} / {value1} 站 · ") : "";
  return v.state === "connecting" ? `${node}${v.question ? t("connections.awaiting.confirmation",{},"等待确认") : stages[v.stage] ?? v.stage}` : v.state === "connected" ? t("connections.connected",{},"已连接") : v.state === "cancelled" ? t("connections.cancelled",{},"已取消") : v.error ? t("connections.failed",{value0:(node),value1:(stages[v.error.stage] ?? v.error.stage),value2:(v.endpoint),value3:(v.error.message)},"{value0}{value1}失败 · {value2}：{value3}") : t("connections.disconnected",{},"已断开");
}
type Call = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
interface Navigation { begin: () => number; accept: (context:Context, revision:number) => Promise<void> }
export class ConnectionsUi {
  private events=new AbortController();
  private stopLocale=subscribeLocale(()=>withLanguageUpdate(()=>{this.progress.setAttribute('aria-label',t('connections.connection.progress'));this.apply(this.views);this.dialog?.repaint();}));
  views: ConnectionView[] = [];
  private refreshing?: Promise<void>;
  private again = false;
  private dialog?: { node: HTMLDialogElement; id: string; attempt: string; submitted: boolean;repaint:()=>void };
  private dismissed = new Set<string>();
  private starting = new Set<string>();
  private navigation?: Navigation;
  private intents = new Map<string, {revision:number;attemptId?:string}>();
  setNavigation(navigation:Navigation) {this.navigation=navigation;}
  private progress = document.createElement("div");
  constructor(private windowId: string, private update: (views: ConnectionView[]) => void, private notify: (text: string) => void, private call: Call = invoke) {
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
      const b = (event.target as Element).closest<HTMLElement>("[data-connect-server],[data-connection-cancel],[data-connection-prompt],[data-disconnect-context],[data-reconnect-server]");
      if (b) void this.action(b).catch(error => notify(String(error)));
    },{signal:this.events.signal});
  }
  async refresh(): Promise<void> {
    if (this.refreshing) { this.again = true; return this.refreshing; }
    this.refreshing = (async () => { do { this.again = false; this.apply(await this.call<ConnectionView[]>("connection", { command: { op: "snapshot" } })); } while (this.again); })().finally(() => { this.refreshing = undefined; });
    return this.refreshing;
  }
  private async send(command: Record<string, unknown>) {
    // Query again after the command so a racing progress event cannot leave stale state.
    await this.call<ConnectionView[]>("connection", { command }); await this.refresh();
  }
  async connect(serverId: string) {
    if (this.starting.has(serverId)) return;
    this.starting.add(serverId);
    const intent={revision:this.navigation?.begin()??0,attemptId:undefined as string|undefined};
    this.intents.set(serverId,intent);
    try {
      await this.refresh();
      const v = this.views.find(v => v.serverId === serverId);
      if (v?.state === "connected" || v?.state === "connecting") intent.attemptId=v.attemptId;
      else {
        const result=await this.call<ConnectionView[]>("connection",{command:{op:'start',serverId}});
        intent.attemptId=result.find(v=>v.serverId===serverId)?.attemptId;
        this.apply(result);
      }
      await this.refresh();
      this.acceptIntents();
    } catch(error) {if(this.intents.get(serverId)===intent)this.intents.delete(serverId);throw error;
    } finally { this.starting.delete(serverId); }
  }
  async cancelAttempt(attemptId:string){await this.send({op:'cancel',attemptId});}
  async continueAttempt(attemptId:string,questionId:string){
    await this.refresh();const view=this.views.find(v=>v.attemptId===attemptId&&v.question?.id===questionId&&v.state==='connecting');
    if(!view)throw new Error(t("connections.connection.question.changed.reopen.it",{},"连接问题已变化，请重新打开菜单"));await this.prompt(view);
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
    const previous = this.views;
    this.dismissed = new Set([...this.dismissed].filter(id => views.some(v => v.question?.id === id)));
    this.views = views; this.update(views);
    const pending = views.filter(v => v.windowId === this.windowId && v.state === "connecting");
    updateDOM(this.progress, pending.map(v => `<div data-dom-key="attempt:${e(v.attemptId)}" data-motion="item"><span>${e(v.endpoint)} · ${e(connectionSummary(v))}</span><button class="sd-quiet" data-connection-cancel="${e(v.attemptId)}">${ht("connections.cancel.connection",{},"取消连接")}</button></div>`).join(""));
    this.progress.hidden = pending.length === 0;
    for (const v of views) {
      const old = previous.find(old => old.attemptId === v.attemptId);
      if (old?.state === "connecting" && old.windowId === this.windowId) {
        if (v.state === "failed") this.notify(v.error?.message ?? t("connections.connection.failed.please.retry",{},"连接失败，请重试"));
      }
    }
    this.acceptIntents();
    if (this.dialog && !views.some(v => v.attemptId === this.dialog!.attempt && v.question?.id === this.dialog!.id)) this.closePrompt();
    if (!this.dialog) {
      const v = views.find(v => v.windowId === this.windowId && v.state === "connecting" && v.question && !this.dismissed.has(v.question.id));
      if (v) void this.prompt(v).catch(error=>this.notify(String(error)));
    }
  }
  private async action(b: HTMLElement) {
    const server = b.dataset.connectServer ?? b.dataset.reconnectServer;
    if (server) {
      await this.connect(server);
    } else if (b.dataset.connectionCancel) await this.send({ op: "cancel", attemptId: b.dataset.connectionCancel });
    else if (b.dataset.connectionPrompt) { const v = this.views.find(v => v.attemptId === b.dataset.connectionPrompt); if (v) await this.prompt(v); }
    else if (b.dataset.disconnectContext) await this.send({ op: "disconnect", context: JSON.parse(b.dataset.disconnectContext) });
  }
  private closePrompt() { if(this.dialog)exitMotion(this.dialog.node);this.dialog?.node.close(); this.dialog?.node.remove(); this.dialog = undefined; }
  private presenting?:string;
  private async prompt(v: ConnectionView) {
    const q = v.question; if (!q || this.dialog?.id === q.id || this.presenting===q.id) return;
    this.presenting=q.id;
    try{await this.call('desktop_present',{attemptId:v.attemptId,questionId:q.id});}finally{this.presenting=undefined;}
    if(!this.views.some(view=>view.attemptId===v.attemptId&&view.question?.id===q.id))return;
    this.closePrompt();
    const node = document.createElement("dialog"); node.className = "catalog-dialog connection-dialog";
    const repaint=()=>{
    const title = q.kind === "credentials" ? t("connections.waiting.for.credentials",{},"补充连接凭据") : q.kind === "targetChange" ? t("connections.reconnect.target.changed",{},"重连目标已变更") : q.previousFingerprint ? t("connections.ssh.host.key.changed",{},"SSH 主机密钥已变化") : t("connections.confirm.ssh.host.identity",{},"确认 SSH 主机身份");
    node.setAttribute("aria-label", title);
    const content = q.kind === "credentials" ? `<p>${ht("connections.hop.2",{value0:(q.nodeIndex + 1),value1:(e(q.name)),value2:(e(q.endpoint))},"第 {value0} 站 · {value1} · {value2}")}</p><p class="hint">${ht("connections.account",{value3:(e(q.username))},"账号 {value3}")}</p>${q.message ? `<p class="error-box" role="alert">${e(q.message)}</p>` : ""}<form id="connection-auth">${q.authentication === "privateKey" ? `<label>${ht("connections.private.key.file",{},"私钥文件")}<div class="connection-key-path"><input name="path" value="${e(q.privateKeyPath ?? "")}" required><button type="button" data-key-picker>${ht("connections.choose.file",{},"选择文件")}</button></div></label>` : ""}<label>${q.authentication === "privateKey" ? t("connections.private.key.passphrase",{},"私钥口令") : t("connections.password",{},"密码")}<input name="secret" type="password" autocomplete="new-password" ${q.authentication === "privateKey" ? "" : "required"}></label><label class="connection-remember"><input name="remember" type="checkbox" ${q.remember ? "checked" : ""}>${ht("connections.remember.on.this.device",{value9:(q.authentication === "privateKey" ? t("connections.passphrase",{},"口令") : t("connections.password",{},"密码"))},"在此设备上记住{value9}")}</label><p class="hint">${ht("connections.save.to.this.connection.after.success.replacing.existing",{},"连接成功后保存到对应资料，替换原凭据；以明文保存在本机文件。取消勾选则仅用于本次连接。")}</p></form>`
      : q.kind === "targetChange" ? `<p>${ht("connections.the.server.address.account.authentication.method.or.access",{},"服务器的地址、账号、认证方式或访问路径已修改。")}</p><dl><dt>${ht("connections.original.connection",{},"原连接")}</dt><dd>${e(q.previousEndpoint)}</dd><dt>${ht("connections.current.target",{},"当前目标")}</dt><dd>${e(q.endpoint)}</dd></dl><p>${ht("connections.reconnecting.with.new.details.will.invalidate.the.old",{},"按新资料重连后，旧会话资源仍会失效。")}</p>`
      : `<p>${ht("connections.hop.2",{value0:(q.nodeIndex + 1),value1:(e(q.name)),value2:(e(q.endpoint))},"第 {value0} 站 · {value1} · {value2}")}</p>${q.previousFingerprint ? `<p class="error-box">${ht("connections.the.saved.host.key.differs.verify.the.server",{},"已记录的主机密钥与本次不同，请核对服务器身份后再更新。")}</p><div class="connection-fingerprint"><span>${ht("connections.previous.fingerprint",{},"原指纹")}</span><code>${e(q.previousFingerprint)}</code><button data-copy-fingerprint="${e(q.previousFingerprint)}" aria-label="${ht("connections.copy.previous.fingerprint",{},"复制原指纹")}">${ht("connections.copy.previous.fingerprint",{},"复制原指纹")}</button></div>` : `<p>${ht("connections.verify.this.server.s.host.fingerprint.credentials.are",{},"请核对该服务器的主机指纹。信任后才会提交此节点的认证凭据。")}</p>`}<div class="connection-fingerprint"><span>${ht("connections.new.fingerprint",{value4:(e(q.algorithm))},"新指纹 · {value4}")}</span><code>${e(q.fingerprint)}</code><button data-copy-fingerprint="${e(q.fingerprint)}" aria-label="${ht("connections.copy.new.fingerprint",{},"复制新指纹")}">${ht("connections.copy.new.fingerprint",{},"复制新指纹")}</button></div>`;
    updateDOM(node, `<header class="catalog-dialog-heading"><h2>${title}</h2></header><section class="connection-prompt-body">${content}<p class="connection-prompt-error error-box" role="alert" hidden></p></section><footer class="catalog-dialog-footer"><button data-prompt-cancel>${ht("connections.cancel.connection",{},"取消连接")}</button><button class="primary" data-prompt-accept>${q.kind === "credentials" ? t("connections.continue.connecting",{},"继续连接") : q.kind === "targetChange" ? t("connections.reconnect.with.new.details",{},"按新资料重连") : q.previousFingerprint ? t("connections.update.fingerprint.and.continue",{},"更新指纹并继续") : t("connections.trust.and.continue",{},"信任并继续")}</button></footer>`);
    };repaint();
    const current = { node, id: q.id, attempt: v.attemptId, submitted: false,repaint }; this.dialog = current;
    const submit = async (cancel: boolean) => {
      if (current.submitted || this.dialog !== current) return;
      if (!cancel && q.kind === "credentials" && !node.querySelector<HTMLFormElement>("form")!.reportValidity()) return;
      current.submitted = true; node.querySelectorAll<HTMLButtonElement>("button").forEach(b => b.disabled = true);
      this.dismissed.add(q.id);
      try {
        if (cancel) await this.send({ op: "cancel", attemptId: v.attemptId });
        else {
          const secret = node.querySelector<HTMLInputElement>('[name="secret"]')?.value ?? "";
          const path = node.querySelector<HTMLInputElement>('[name="path"]')?.value ?? null;
          const remember = node.querySelector<HTMLInputElement>('[name="remember"]')?.checked ?? false;
          await this.send({ op: "answer", attemptId: v.attemptId, questionId: q.id, answer: q.kind === "credentials" ? { kind: "credentials", secret, privateKeyPath: path, remember } : { kind: q.kind, accept: true } });
        }
        if (this.dialog === current) this.closePrompt();
        await this.refresh();
      } catch (error) {
        this.dismissed.delete(q.id);
        if (this.dialog !== current) return;
        current.submitted = false; node.querySelectorAll<HTMLButtonElement>("button").forEach(b => b.disabled = false);
        const target = node.querySelector<HTMLElement>(".connection-prompt-error")!; target.hidden = false; target.textContent = String(error);
      } finally { const input = node.querySelector<HTMLInputElement>('[name="secret"]'); if (input) input.value = ""; }
    };
    node.addEventListener("cancel", event => { event.preventDefault(); void submit(true); });
    node.querySelector("[data-prompt-cancel]")!.addEventListener("click", () => void submit(true));
    node.querySelector("[data-prompt-accept]")!.addEventListener("click", () => void submit(false));
    node.querySelector("form")?.addEventListener("submit", event => { event.preventDefault(); void submit(false); });
    node.querySelector("[data-key-picker]")?.addEventListener("click", () => { void chooseLocalPath("privateKey").then(path => { if (typeof path === "string" && this.dialog === current) node.querySelector<HTMLInputElement>('[name="path"]')!.value = path; }).catch(error => this.notify(String(error))); });
    node.querySelectorAll<HTMLButtonElement>("[data-copy-fingerprint]").forEach(button => button.addEventListener("click", () => {
      void this.call("clipboard_text", { operation: "write", text: button.dataset.copyFingerprint }).then(() => { button.textContent = t("connections.copied",{},"已复制"); }).catch(error => {
        const target = node.querySelector<HTMLElement>(".connection-prompt-error")!; target.hidden = false; target.textContent = t("connections.copy.failed",{value0:(error)},"复制失败：{value0}");
      });
    }));
    document.body.append(node); node.showModal();enterMotion(node); node.querySelector<HTMLElement>("input,button")?.focus();
  }
  dispose(){this.stopLocale();this.events.abort();this.closePrompt();this.progress.remove();this.intents.clear();}

}
