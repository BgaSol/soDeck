interface CloseIntent { valid: () => boolean; close: () => Promise<unknown> }
interface Press { tab: HTMLElement; intent: CloseIntent; pointer: number; x: number; y: number }

/** Mouse input only; each host owns the target and its close/hide lifecycle. */
export class TabCloseGesture {
  private events = new AbortController();
  private press?: Press;
  private suppressAux = false;
  constructor(private root: HTMLElement, capture: (tab: HTMLElement) => CloseIntent | undefined) {
    const signal = this.events.signal, doc = root.ownerDocument;
    doc.addEventListener('pointerdown', () => { this.cancel(); this.suppressAux = false; }, { capture: true, signal });
    root.addEventListener('pointerdown', event => {
      if (event.pointerType !== 'mouse' || !event.isPrimary || event.button !== 1 || event.buttons !== 4) return;
      const tab = (event.target as Element).closest<HTMLElement>('[data-tab-id]');
      if (!tab || !root.contains(tab)) return;
      const intent = capture(tab);
      if (!intent?.valid()) return;
      event.preventDefault(); this.suppressAux = true;
      this.press = { tab, intent, pointer: event.pointerId, x: event.clientX, y: event.clientY };
      try { root.setPointerCapture(event.pointerId); } catch { this.cancel(); }
    }, { signal });
    root.addEventListener('mousedown', event => { if (event.button === 1 && this.suppressAux) event.preventDefault(); }, { signal });
    doc.addEventListener('auxclick', event => {
      if (event.button === 1 && this.suppressAux) { event.preventDefault(); this.suppressAux = false; }
    }, { capture: true, signal });
    doc.addEventListener('pointermove', event => {
      const press = this.press;
      if (press && (event.pointerId !== press.pointer || event.buttons !== 4 || !this.hit(press, event))) this.cancel();
    }, { capture: true, signal });
    doc.addEventListener('pointerup', event => {
      const press = this.press;
      if (!press || event.pointerId !== press.pointer) return;
      const valid = event.button === 1 && event.buttons === 0 && this.hit(press, event) && press.intent.valid();
      this.cancel();
      if (valid) { event.preventDefault(); void press.intent.close(); }
    }, { capture: true, signal });
    for (const name of ['pointercancel', 'lostpointercapture'] as const) doc.addEventListener(name, event => {
      if (event.pointerId === this.press?.pointer) this.cancel();
    }, { capture: true, signal });
    root.addEventListener('scroll', () => this.cancel(), { capture: true, signal });
    doc.addEventListener('keydown', event => { if (event.key === 'Escape') this.cancel(); }, { capture: true, signal });
    doc.addEventListener('visibilitychange', () => { if (doc.hidden) this.cancel(); }, { signal });
    doc.defaultView?.addEventListener('blur', () => this.cancel(), { signal });
  }
  private hit(press: Press, event: PointerEvent) {
    return Math.hypot(event.clientX - press.x, event.clientY - press.y) < 6
      && this.root.contains(press.tab) && !press.tab.closest('[hidden],[inert]')
      && press.tab.contains(this.root.ownerDocument.elementFromPoint(event.clientX, event.clientY));
  }
  validate() { if (this.press && (!this.root.contains(this.press.tab) || !this.press.intent.valid())) this.cancel(); }
  cancel() {
    const press = this.press; this.press = undefined;
    if (press && this.root.hasPointerCapture(press.pointer)) this.root.releasePointerCapture(press.pointer);
  }
  dispose() { this.cancel(); this.suppressAux = false; this.events.abort(); }
}
