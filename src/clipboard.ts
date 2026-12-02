import {t,ht} from './localization.ts';
const LIMIT = 256 * 1024;
const CHUNK = 2048; // UTF-16 units; even JSON-escaped control text fits UI v2's 24 KiB frame.
interface Transfer { id: string; text: string; length: number; offset: number; expires: number; kind: "reading" | "read" | "write"; valid: () => boolean }
export class ClipboardBridge {
  private transfers = new Map<string, Transfer>();
  private pending = new Set<string>(); // Discard cannot stop native reads; keep their single-flight bound until they return.
  private read: () => Promise<string>;
  private write: (text: string) => Promise<void>;
  constructor(read: () => Promise<string>, write: (text: string) => Promise<void>) { this.read=read;this.write=write; }
  discard(surface: string) { this.transfers.delete(surface); }
  retain(surface?: string) {
    for (const owner of this.transfers.keys()) if (owner !== surface) this.discard(owner);
  }
  private check(surface: string, transfer: Transfer) {
    if (this.transfers.get(surface) !== transfer) throw new Error(t("clipboard.clipboard.operation.expired.please.retry",{},"剪贴板操作已失效，请重试"));
    if (!transfer.valid()) { this.discard(surface); throw new Error(t("clipboard.the.terminal.or.page.changed.please.repeat.the",{},"终端或页面已切换，请重新操作剪贴板")); }
    if (transfer.expires < Date.now()) { this.discard(surface); throw new Error(t("clipboard.clipboard.operation.expired.please.retry",{},"剪贴板操作已失效，请重试")); }
  }
  async request(surface: string, request: Record<string, unknown>, valid: () => boolean) {
    if (!request || typeof request !== "object" || new TextEncoder().encode(JSON.stringify(request)).length > 24000) throw new Error(t("clipboard.clipboard.request.exceeds.the.control.frame.limit",{},"剪贴板请求超过控制帧上限"));
    if (!valid()) throw new Error(t("clipboard.the.terminal.or.page.changed.please.repeat.the",{},"终端或页面已切换，请重新操作剪贴板"));
    if (request.op === "read" || request.op === "beginWrite") {
      const reading = request.op === "read", length = reading ? 0 : Number(request.length);
      if (!Number.isSafeInteger(length) || length < 0 || length > LIMIT) throw new Error(t("clipboard.clipboard.text.exceeds.256.kib",{},"剪贴板文本超过 256 KiB"));
      if (reading && this.pending.has(surface)) throw new Error(t("clipboard.clipboard.read.is.still.pending",{},"剪贴板读取尚未完成"));
      this.retain(surface);
      const transfer: Transfer = {id:crypto.randomUUID(),text:"",length,offset:0,expires:Date.now()+15000,kind:reading?"reading":"write",valid};
      this.transfers.set(surface, transfer);
      if (!reading) return {id:transfer.id};
      this.pending.add(surface);
      try {
        const text = await this.read(); this.check(surface, transfer);
        if (new TextEncoder().encode(text).length > LIMIT) throw new Error(t("clipboard.clipboard.exceeds.256.kib.paste.in.smaller.parts",{},"剪贴板超过 256 KiB，请分段粘贴；本次未发送"));
        transfer.text = text; transfer.length = text.length; transfer.kind = "read";
        if (!text.length) this.discard(surface);
        return {id:transfer.id, length: text.length};
      } catch (error) {
        if (this.transfers.get(surface) === transfer) this.discard(surface);
        throw error;
      } finally { this.pending.delete(surface); }
    }
    const transfer = this.transfers.get(surface);
    if (!transfer || transfer.id !== request.id) throw new Error(t("clipboard.clipboard.operation.expired.please.retry",{},"剪贴板操作已失效，请重试"));
    this.check(surface, transfer);
    if (request.op === "chunk" && transfer.kind === "read") {
      const offset=Number(request.offset);
      if (!Number.isSafeInteger(offset) || offset < 0 || offset > transfer.length) throw new Error(t("clipboard.invalid.clipboard.chunk.offset",{},"剪贴板分块位置无效"));
      const text=transfer.text.slice(offset,offset+CHUNK);
      if(offset+text.length>=transfer.length)this.discard(surface);
      return {text};
    }
    if (request.op === "writeChunk" && transfer.kind === "write") {
      if(typeof request.text!=="string" || request.text.length>CHUNK || request.offset!==transfer.offset || transfer.offset+request.text.length>transfer.length) throw new Error(t("clipboard.invalid.clipboard.chunk.order.or.size",{},"剪贴板分块顺序或大小无效"));
      transfer.text+=request.text;transfer.offset+=request.text.length;
      return {};
    }
    if (request.op === "commitWrite" && transfer.kind === "write") {
      this.discard(surface);
      if(transfer.offset!==transfer.length || new TextEncoder().encode(transfer.text).length>LIMIT)throw new Error(t("clipboard.clipboard.text.is.incomplete.or.exceeds.256.kib",{},"剪贴板文本不完整或超过 256 KiB"));
      await this.write(transfer.text);return {};
    }
    throw new Error(t("clipboard.unknown.clipboard.operation",{},"未知剪贴板操作"));
  }
}
