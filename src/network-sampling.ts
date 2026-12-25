import type { ConnectionsUi } from './connections';
import type { Shell } from './shell';

/** Only the visible status page or the current workspace can own a sample timer. */
export class NetworkSampling {
  private consumer?: string;
  private active = false;
  private interval?: ReturnType<typeof setInterval>;
  private expiry?: ReturnType<typeof setTimeout>;

  constructor(private shell: Shell, private connections: ConnectionsUi) {}

  get needed() { return !!this.consumer; }

  update(paused: boolean, detailsChanged: boolean) {
    const server = this.shell.workbenchServer;
    const status = this.shell.visibleConsolePage === 'status' && !paused;
    const next = status ? 'status' : server && 'workbench/' + server;
    const switched = this.consumer !== next;
    if (!switched && !detailsChanged) return;
    const active = !!next && this.connections.views.some(view =>
      (status || view.serverId === server) && (view.state === 'connected' || view.state === 'connecting'));
    const stopped = !switched && this.active && !active;
    if (switched || this.active !== active) this.stop();
    this.consumer = next;
    this.active = active;
    if (!next) {
      this.shell.cancelNetworkRefresh();
      return;
    }
    // The full read always takes precedence over a periodic sample.
    void this.shell.read(['network']);
    if (stopped) this.checkExpiry();
  }

  received() {
    if (!this.consumer || this.shell.networkStale) {
      clearInterval(this.interval);
      this.interval = undefined;
      return;
    }
    if (this.active) {
      if (!this.interval) this.interval = setInterval(() => this.shell.sampleNetwork(), 1000);
      return;
    }
    // A page can open just after disconnect, inside the last rate window.
    const network = this.shell.snapshot?.network;
    const server = this.shell.workbenchServer;
    if (!this.expiry && network && [...network.servers, ...network.plugins].some(row =>
      (!server || server === row.serverId) && (row.sentPerSecond || row.receivedPerSecond))) {
      this.checkExpiry();
    }
  }

  private checkExpiry() {
    // Keep the handle until demand changes. A delayed response or rounded
    // non-zero reading must not turn this one final check into a new poll.
    this.expiry = setTimeout(() => void this.shell.read(['network']), 3100);
  }

  stop() {
    clearInterval(this.interval);
    clearTimeout(this.expiry);
    this.interval = this.expiry = undefined;
    this.consumer = undefined;
    this.active = false;
  }
}
