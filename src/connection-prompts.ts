import { updateDOM } from "./dom-update";
import { chooseLocalPath } from "./desktop";
import { ht, t } from "./localization";
import { enterMotion, exitMotion } from "./motion.js";
import { escape as e } from "./ui";
import type { ConnectionView } from "./connections";

type Question = NonNullable<ConnectionView["question"]>;
interface Prompt {
  attemptId: string;
  question: Question;
  node: HTMLDialogElement;
  state: "presenting" | "open" | "sending" | "reread";
}

function fingerprint(label: string, value: string, copy: string) {
  return `<div class="connection-fingerprint">
    <div><strong>${label}</strong>
      <button class="sd-quiet" data-copy-fingerprint="${e(value)}" aria-label="${copy}">${copy}</button>
    </div>
    <code>${e(value)}</code>
  </div>`;
}

function promptContent(q: Question) {
  if (q.kind === "targetChange") return {
    title: t("connections.reconnect.target.changed"),
    accept: ht("connections.reconnect.with.new.details"),
    body: `<p>${ht("connections.the.server.address.account.authentication.method.or.access")}</p>
      <dl><dt>${ht("connections.original.connection")}</dt><dd>${e(q.previousEndpoint)}</dd>
      <dt>${ht("connections.current.target")}</dt><dd>${e(q.endpoint)}</dd></dl>
      <p>${ht("connections.reconnecting.with.new.details.will.invalidate.the.old")}</p>`,
  };
  const target = ht("connections.hop.2", {value0: q.nodeIndex + 1, value1: e(q.name), value2: e(q.endpoint)});
  if (q.kind === "hostKey") {
    const old = q.previousFingerprint;
    return {
      title: t(old ? "connections.ssh.host.key.changed" : "connections.confirm.ssh.host.identity"),
      accept: ht(old ? "connections.update.fingerprint.and.continue" : "connections.trust.and.continue"),
      body: `<div id="host-key-guidance">
          <p><strong>${target}</strong></p>
          ${old ? `<p class="error-box">${ht("connections.hostKey.changedRisk")}</p>
            <p>${ht("connections.hostKey.verify")}</p>` : `<p>${ht("connections.verify.this.server.s.host.fingerprint.credentials.are")}</p>`}
        </div>
        ${fingerprint(ht("connections.new.fingerprint", {value4: e(q.algorithm)}), q.fingerprint, ht("connections.copy.new.fingerprint"))}
        ${old ? fingerprint(ht("connections.previous.fingerprint"), old, ht("connections.copy.previous.fingerprint")) : ""}
        ${old ? `<p class="host-key-scope">${ht("connections.hostKey.scope")}</p>` : ""}`,
    };
  }
  const key = q.authentication === "privateKey";
  return {
    title: t("connections.waiting.for.credentials"),
    accept: ht("connections.continue.connecting"),
    body: `<p>${target}</p><p class="hint">${ht("connections.account", {value3: e(q.username)})}</p>
      ${q.message ? `<p class="error-box" role="alert">${e(q.message)}</p>` : ""}
      <form id="connection-auth">
        ${key ? `<label>${ht("connections.private.key.file")}
          <div class="connection-key-path"><input name="path" value="${e(q.privateKeyPath)}" required>
          <button type="button" data-key-picker>${ht("connections.choose.file")}</button></div></label>` : ""}
        <label>${ht(key ? "connections.private.key.passphrase" : "connections.password")}
          <input name="secret" type="password" autocomplete="new-password" ${key ? "" : "required"}></label>
        <label class="connection-remember"><input name="remember" type="checkbox" ${q.remember ? "checked" : ""}>
          ${ht("connections.remember.on.this.device", {value9: ht(key ? "connections.passphrase" : "connections.password")})}</label>
        <p class="hint">${ht("connections.save.to.this.connection.after.success.replacing.existing")}</p>
      </form>`,
  };
}

function answer({question, node}: Prompt) {
  if (question.kind !== "credentials") return {kind: question.kind, accept: true};
  return {
    kind: question.kind,
    secret: node.querySelector<HTMLInputElement>('[name="secret"]')!.value,
    privateKeyPath: node.querySelector<HTMLInputElement>('[name="path"]')?.value || null,
    remember: node.querySelector<HTMLInputElement>('[name="remember"]')!.checked,
  };
}

function clearSecret(node: HTMLDialogElement) {
  const input = node.querySelector<HTMLInputElement>('[name="secret"]');
  if (input) input.value = "";
}

// Only the current question owns a dialog. Other questions stay in the core snapshot.
export class ConnectionPrompts {
  private active?: Prompt;
  private manual = new Set<string>();

  constructor(private host: {
    call: <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
    refresh: () => Promise<void>;
    answered: (attemptId: string, result: ConnectionView[]) => void;
    reschedule: () => void;
    beforeOpen: () => void;
    notify: (message: string) => void;
  }) {}

  needsRetry(id: string) { return this.manual.has(id); }

  apply(pending: ConnectionView[]) {
    const current = this.active;
    if (current && !pending.some(v => v.attemptId === current.attemptId && v.question?.id === current.question.id)) {
      this.close();
    }
    for (const id of this.manual) if (!pending.some(v => v.question?.id === id)) this.manual.delete(id);
    if (this.active) return;
    const next = pending.find(v => v.question && !this.manual.has(v.question.id));
    if (next?.question) void this.open(next.attemptId, next.question);
  }

  resume(attemptId: string, question: Question) {
    if (this.active) return;
    this.manual.delete(question.id);
    void this.open(attemptId, question);
  }

  private async open(attemptId: string, question: Question) {
    const node = document.createElement("dialog");
    const current: Prompt = {attemptId, question, node, state: "presenting"};
    this.active = current;
    try {
      await this.host.call("desktop_present", {attemptId, questionId: question.id});
      if (this.active !== current) return;
      this.host.beforeOpen();
      node.className = "catalog-dialog connection-dialog";
      if (question.kind === "hostKey") {
        node.classList.add("host-key-dialog");
        node.setAttribute("aria-describedby", "host-key-guidance");
      }
      current.state = "open";
      this.repaint();
      node.addEventListener("cancel", event => { event.preventDefault(); void this.submit(current, true); });
      node.addEventListener("submit", event => { event.preventDefault(); void this.submit(current, false); });
      node.addEventListener("click", event => {
        const button = (event.target as Element).closest("button");
        if (!button || button.disabled || this.active !== current) return;
        if (button.matches("[data-prompt-cancel],[data-prompt-close]")) void this.submit(current, true);
        else if (button.matches("[data-prompt-accept],[data-prompt-reload]")) void this.submit(current, false);
        else if (button.dataset.copyFingerprint) void this.copy(current, button);
        else if (button.hasAttribute("data-key-picker")) void this.pickKey(current);
      });
      const focus = question.kind === "hostKey" && question.previousFingerprint ? "[data-prompt-cancel]" : "input,button";
      node.querySelector<HTMLElement>(focus)!.autofocus = true;
      document.body.append(node);
      node.showModal();
      enterMotion(node);
    } catch (error) {
      if (this.active !== current) return;
      this.defer(current);
      this.host.notify(String(error));
    }
  }

  private defer(current: Prompt) {
    this.manual.add(current.question.id);
    this.close();
    this.host.reschedule();
  }

  repaint() {
    const current = this.active;
    if (!current || current.state === "presenting") return;
    const {question, node} = current;
    const {title, body, accept} = promptContent(question);
    node.setAttribute("aria-label", title);
    updateDOM(node, `<header class="catalog-dialog-heading"><h2>${e(title)}</h2></header>
      <section class="connection-prompt-body">${body}
        <p class="connection-prompt-error error-box" role="alert" hidden></p></section>
      <footer class="catalog-dialog-footer">
        <button data-prompt-cancel>${ht("connections.cancel.connection")}</button>
        <button class="primary" data-prompt-accept>${accept}</button>
        <button data-prompt-close hidden>${ht("components.close")}</button>
        <button class="primary" data-prompt-reload hidden>${ht("console.read.again")}</button>
      </footer>`);
    this.controls(current);
  }

  private controls({node, state}: Prompt, message = "") {
    const unknown = state === "reread";
    for (const control of node.querySelectorAll<HTMLInputElement | HTMLButtonElement>("input,button")) {
      const recovery = control.matches("[data-prompt-reload],[data-prompt-close]");
      if (control.closest("footer")) control.hidden = unknown !== recovery;
      control.disabled = state === "sending" || unknown !== recovery;
    }
    if (unknown) message = t("connections.prompt.unknown");
    const error = node.querySelector<HTMLElement>(".connection-prompt-error")!;
    error.hidden = !message;
    error.textContent = message;
    if (message) error.scrollIntoView({block: "nearest"});
  }

  private async submit(current: Prompt, cancel: boolean) {
    const {attemptId, question, node, state} = current;
    if (this.active !== current || state === "sending") return;
    if (state === "reread" && cancel) return this.defer(current);
    if (state === "open" && !cancel && node.querySelector("form")?.reportValidity() === false) return;

    current.state = "sending";
    let failure = "";
    if (state === "open") {
      const command = cancel ? {op: "cancel", attemptId}
        : {op: "answer", attemptId, questionId: question.id, answer: answer(current)};
      clearSecret(node);
      this.controls(current);
      let result: ConnectionView[] | undefined;
      try {
        result = await this.host.call<ConnectionView[]>("connection", {command});
      } catch (error) {
        if (this.active !== current) return;
        failure = String(error);
      }
      if (result) {
        if (this.active === current) this.host.answered(attemptId, result);
        return;
      }
    }
    // A missing receipt says nothing about delivery. Read the original question, never replay an answer.
    this.controls(current);
    try {
      await this.host.refresh();
      if (this.active !== current) return;
      current.state = "open";
      this.controls(current, failure);
      node.querySelector<HTMLElement>('input,[data-prompt-cancel]')!.focus();
    } catch {
      if (this.active !== current) return;
      current.state = "reread";
      this.controls(current);
      node.querySelector<HTMLElement>("[data-prompt-reload]")!.focus();
    }
  }

  private async pickKey(current: Prompt) {
    try {
      const path = await chooseLocalPath("privateKey");
      if (typeof path === "string" && this.active === current && current.state === "open") {
        current.node.querySelector<HTMLInputElement>('[name="path"]')!.value = path;
      }
    } catch (error) {
      if (this.active === current) this.host.notify(String(error));
    }
  }

  private async copy(current: Prompt, button: HTMLButtonElement) {
    const buttons = current.node.querySelectorAll<HTMLButtonElement>("[data-copy-fingerprint]");
    try {
      await this.host.call("clipboard_text", {operation: "write", text: button.dataset.copyFingerprint});
      if (this.active !== current || current.state !== "open") return;
      for (const item of buttons) item.textContent = item === button ? t("connections.copied") : item.getAttribute("aria-label");
      this.controls(current);
    } catch (error) {
      if (this.active === current && current.state === "open") this.controls(current, t("connections.copy.failed", {value0: String(error)}));
    }
  }

  private close() {
    const node = this.active?.node;
    this.active = undefined;
    if (!node?.isConnected) return;
    clearSecret(node);
    exitMotion(node);
    node.close();
    node.remove();
  }

  dispose() {
    this.close();
    this.manual.clear();
  }
}
