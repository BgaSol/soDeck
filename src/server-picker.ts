import {withLanguageUpdate} from './dom-update';
import {t,ht,subscribeLocale,locale} from './localization.ts';
import { address, serverApi, type Catalog } from "./server-api";
import type { ConnectionView } from "./connections";
import { connectionSummary, questionStatus } from "./connection-presentation";
import { escape as e } from "./ui";
import { attachMenuPosition, type MenuPosition } from "./menu-position.js";

/** A view of the saved catalog; connection and authentication stay in ConnectionsUi. */
export class ServerPicker {
  private stopLocale=subscribeLocale(()=>withLanguageUpdate(()=>{this.node.setAttribute('aria-label',t('server.picker.choose.server'));this.search.placeholder=t('server.picker.search.name.address.account.or.tag');this.search.setAttribute('aria-label',t('server.picker.search.servers'));this.render();}));
  private node = document.createElement("div");
  private search: HTMLInputElement;
  private list: HTMLElement;
  private catalog?: Catalog;
  private connections: ConnectionView[] = [];
  private loading = false;
  private error = "";
  private generation = 0;
  private positioner?: MenuPosition;
  constructor(private anchor: HTMLButtonElement, private connect: (id: string) => Promise<void>, private notify: (text: string) => void, private windowId = 'main') {
    this.node.className = "server-picker sd-menu";
    this.node.id = "server-picker";
    this.node.popover = "auto";
    this.node.setAttribute("role", "dialog");
    this.node.setAttribute("aria-label", t("server.picker.choose.server",{},"选择服务器"));
    this.node.innerHTML = `<input type="search" aria-label="${ht("server.picker.search.servers",{},"搜索服务器")}" placeholder="${ht("server.picker.search.name.address.account.or.tag",{},"搜索名称、地址、账号或标签")}" autofocus><div class="server-picker-list"></div>`;
    this.search = this.node.querySelector("input")!;
    this.list = this.node.querySelector(".server-picker-list")!;
    document.body.append(this.node);
    anchor.setAttribute("aria-controls", this.node.id);
    anchor.popoverTargetElement = this.node;
    this.node.addEventListener("beforetoggle", event => {
      if (event.newState === "open") { this.search.value = ""; this.loading = true; this.error = ""; this.render(); }
      else { this.generation++; this.stopPosition(); }
    });
    this.node.addEventListener("toggle", () => {
      anchor.setAttribute("aria-expanded", String(this.open));
      if (this.open) { this.startPosition(); void this.refresh(); }
    });
    this.search.addEventListener("input", () => this.render());
    this.node.addEventListener("keydown", event => this.key(event));
    this.node.addEventListener("click", event => {
      const button = (event.target as Element).closest<HTMLButtonElement>("button");
      if (!button || button.disabled) return;
      if (button.hasAttribute("data-picker-retry")) { void this.refresh(); return; }
      const id = button.dataset.serverId;
      if (id) { this.close(true); void this.connect(id).catch(error => this.notify(String(error))); }
    });
  }
  private get open() { return this.node.matches(":popover-open"); }
  show() {if(!this.open)this.node.showPopover();}
  setConnections(views: ConnectionView[]) { this.connections = views; if (this.open) this.render(); }
  async refresh() {
    if (!this.open) return;
    const generation = ++this.generation;
    this.loading = true; this.error = ""; this.render();
    try {
      const catalog = await serverApi.read();
      if (generation !== this.generation) return;
      this.catalog = catalog; this.error = catalog.error ?? "";
    } catch (error) { if (generation === this.generation) this.error = String(error); }
    finally { if (generation === this.generation) { this.loading = false; if (this.open) this.render(); } }
  }
  private render() {
    const focused = this.list.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset.serverId : undefined;
    const query = this.search.value.trim().toLocaleLowerCase();
    const tags = (ids: string[]) => ids.map(id=>this.catalog?.tags.find(t=>t.id===id)?.name??id).join("、") || t("server.picker.no.tags",{},"无标签");
    const servers = (this.catalog?.servers ?? []).filter(s => [s.name, address(s), s.username, tags(s.tagIds)].join(" ").toLocaleLowerCase().includes(query))
      .sort((a, b) => a.name.localeCompare(b.name, locale().language, { numeric: true }));
    this.list.innerHTML = this.error ? `<p role="alert">${e(this.error)}</p><button data-picker-retry>${ht("server.picker.read.again",{},"重新读取")}</button>`
      : this.loading && !this.catalog ? `<p role="status">${ht("server.picker.reading.servers",{},"正在读取服务器…")}</p>` : servers.length ? servers.map(s => {
        const v = this.connections.find(v => v.serverId === s.id), busy = v?.state === "connecting";
        const status = busy ? v.question ? questionStatus(v.question) : t("server.picker.connecting",{},"正在连接") : v?.state === "connected" ? t("server.picker.open",{},"已打开") : v?.state === "disconnected" ? t("server.picker.disconnected",{},"已断线") : "";
        const title = [`${s.username}@${address(s)}`, tags(s.tagIds), busy && v.question && connectionSummary(v, this.windowId)].filter(Boolean).join(' · ');
        return `<button data-server-id="${e(s.id)}" ${busy ? "disabled" : ""} title="${e(title)}"><span class="server-picker-record"><strong>${e(s.name)}</strong><span>${e(s.username)}@${e(address(s))} · ${e(tags(s.tagIds))}</span></span><span class="server-picker-state">${e(status)}</span></button>`;
      }).join("") : `<p role="status">${this.catalog?.servers.length ? t("server.picker.no.matching.servers",{},"没有匹配的服务器") : t("server.picker.no.servers.add.one.in.server.management.first",{},"暂无服务器，请先在服务器管理中添加")}</p>`;
    if (focused) (this.list.querySelector<HTMLButtonElement>(`[data-server-id="${CSS.escape(focused)}"]:not(:disabled)`) ?? this.search).focus();
    this.position();
  }
  private key(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); this.close(true); return; }
    const buttons = [...this.list.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    if (event.key === "Enter" && event.target === this.search) { event.preventDefault(); buttons[0]?.click(); }
    if (["ArrowDown", "ArrowUp"].includes(event.key) || (event.target !== this.search && ["Home", "End"].includes(event.key))) {
      event.preventDefault();
      const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
      const next = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : event.key === "ArrowUp" ? (index < 0 ? buttons.length - 1 : (index - 1 + buttons.length) % buttons.length) : (index + 1) % buttons.length;
      buttons[next]?.focus();
    }
  }
  private close(focus: boolean) { this.stopPosition(); this.node.hidePopover(); if (focus && this.anchor.isConnected) this.anchor.focus(); }
  dispose() {this.stopLocale(); this.generation++; this.stopPosition(); this.node.remove(); }
  private stopPosition() { this.positioner?.dispose(); this.positioner = undefined; }
  private startPosition() {
    this.stopPosition();
    const handle = attachMenuPosition(this.node, this.anchor, {
      isValid: () => this.open,
      onInvalid: () => this.close(false),
    });
    this.positioner = handle;
    void handle.ready.then(ready => {
      if (ready && this.open && this.positioner === handle) this.search.focus();
    });
  }
  private position() {
    if (this.open) void this.positioner?.update();
  }
}
