import { t, ht } from "./localization";
import { escape as e, icon } from "./ui";
import { resourceIcon } from "./plugin-icons";
import {
  panelGeometry,
  zoneGeometry,
  type PanelWidths,
} from "./sidebar-layout";
import {
  activeTool,
  dockKey,
  dockLocations,
  type WorkbenchHost,
  type Definition,
  type View,
  type ToolEntry,
  type DockLocation,
  type PanelSide,
  type PanelZone,
} from "./workbench-model";

type ResizeKind = "width" | "ratio";
interface Draft {
  kind: ResizeKind;
  side: PanelSide;
  value: number;
  initial: number;
  otherWidth: number;
  handle: HTMLElement;
  pointer?: number;
  origin: number;
  extent: number;
  hostId: string;
  revision: number;
  focus?: HTMLElement;
}
interface DockRect {
  workspaceId: string;
  hostId: string;
  revision: number;
  side: PanelSide;
  zone: PanelZone;
  x: number;
  y: number;
  width: number;
  height: number;
  tools: { key: string; center: number }[];
}
/** Owns side chrome and temporary geometry, never plugin views or business resources. */
export class SidebarWorkbench {
  private host?: WorkbenchHost;
  private views: View[] = [];
  private draft?: Draft;
  private preferred?: DockLocation;
  private effective = new Map<string, boolean>();
  private events = new AbortController();
  private pending = new Set<Promise<unknown>>();
  private overrides = new Map<string, number>();
  private flight: Promise<unknown> = Promise.resolve();
  private lastViewport?: string;
  private disposed = false;
  private selected = new Map<string, string | null>();
  private dragPoint?: { x: number; y: number; key: string };
  private scrollFrame?: number;
  constructor(
    private node: HTMLElement,
    private workspaceId: string,
    private update: (node: Element, html: string) => void,
    private schedule: () => void,
    private commit: (action: Record<string, unknown>) => Promise<unknown>,
    private cancelDrag: () => void,
    private notify: (error: string) => void,
  ) {
    const signal = this.events.signal;
    node.addEventListener("pointerdown", this.down, { signal });
    node.addEventListener("pointermove", this.move, { signal });
    node.addEventListener(
      "pointerup",
      (event) => {
        if (this.draft?.pointer === event.pointerId) {
          this.move(event);
          this.finish(true);
        }
      },
      { signal },
    );
    for (const name of ["pointercancel", "lostpointercapture"] as const)
      node.addEventListener(
        name,
        (event) => {
          if (this.draft?.pointer === event.pointerId) this.finish(false);
        },
        { signal },
      );
    node.addEventListener("keydown", this.key, { signal });
    node.addEventListener(
      "focusout",
      (event) => {
        if (
          this.draft?.pointer === undefined &&
          event.target === this.draft?.handle
        )
          this.finish(true);
      },
      { signal },
    );
    node.addEventListener(
      "dblclick",
      (event) => {
        const handle = (event.target as Element).closest<HTMLElement>(
          '[data-sidebar-size="ratio"]',
        );
        if (handle) {
          this.begin(handle);
          if (this.draft) {
            this.draft.value = 0.5;
            this.finish(true);
          }
        }
      },
      { signal },
    );
    window.addEventListener("blur", () => this.cancel(), { signal });
  }
  get busy() {
    return !!this.draft;
  }
  prefer(location: DockLocation) {
    this.preferred = location;
    this.schedule();
  }
  requested(location: DockLocation) {
    return this.host ? activeTool(this.host, location) : null;
  }
  visible(location: DockLocation) {
    return this.effective.get(dockKey(location)) === true;
  }
  paint(
    host: WorkbenchHost,
    views: View[],
    definitions: Record<string, Definition>,
    entries: ToolEntry[],
    unavailable: { key: string; side?: string; zone?: string }[] = [],
  ) {
    if (this.draft && this.draft.hostId !== host.id) this.cancel();
    this.host = host;
    this.views = views;
    for (const side of ["left", "right"] as const) {
      this.node
        .querySelector("." + side + "-rail")
        ?.setAttribute("aria-label", t("components." + side + ".components"));
      this.node
        .querySelector('[data-sidebar-size="width"][data-side="' + side + '"]')
        ?.setAttribute("aria-label", t("components." + side + ".panel.width"));
    }
    if (this.node.hidden) this.cancel();
    for (const side of ["left", "right"] as const) {
      const rail = this.node.querySelector("." + side + "-rail")!;
      if (!rail.querySelector("[data-tool-zone]"))
        this.update(
          rail,
          ["top", "bottom"]
            .map(
              (zone) =>
                '<div class="rail-group" data-tool-zone="' +
                zone +
                '" data-side="' +
                side +
                '"></div>',
            )
            .join("") +
            '<button class="component-more sd-icon" data-component-action="more" data-key="' +
            side +
            '" aria-label="' +
            ht("sidebar.more") +
            '">' +
            icon("more") +
            "</button>",
        );
      for (const zone of ["top", "bottom"] as const) {
        const location = { side, zone },
          g = host.sidebars[side][zone],
          target = rail.querySelector('[data-tool-zone="' + zone + '"]')!;
        const slots = g.entries.map((slot) => ({
          slot,
          d: definitions[slot.definitionKey],
          tool: entries.find((t) => t.key === slot.definitionKey),
        }));
        this.update(
          target,
          slots
            .filter(
              ({ slot, tool }) =>
                tool?.pinned ||
                g.expandedKey === slot.definitionKey ||
                !definitions[slot.definitionKey]?.available,
            )
            .map(({ slot, d, tool }) => {
              const selected = g.expandedKey === slot.definitionKey,
                title = d?.title ?? slot.definitionKey,
                available = tool?.available ?? d?.available ?? false;
              return (
                '<button class="sd-icon tool-entry" data-tool-key="' +
                e(slot.definitionKey) +
                '" data-component-action="' +
                (available ? "toggle" : "unavailable") +
                '" data-key="' +
                e(slot.definitionKey) +
                '" data-side="' +
                side +
                '" data-zone="' +
                zone +
                '" aria-expanded="' +
                selected +
                '" aria-label="' +
                e(title) +
                '" aria-description="' +
                e(t("sidebar.location." + side + "." + zone)) +
                '" title="' +
                e(
                  title +
                    " · " +
                    (d?.pluginName ?? t("sidebar.unavailable")) +
                    " · " +
                    t("sidebar.location." + side + "." + zone),
                ) +
                '">' +
                icon(resourceIcon(d?.iconUrl, d?.icon ?? "plug")) +
                "</button>"
              );
            })
            .join(""),
        );
        const previous = this.selected.get(dockKey(location));
        this.selected.set(dockKey(location), g.expandedKey);
        if (g.expandedKey && g.expandedKey !== previous) {
          const button = target.querySelector<HTMLElement>(
            '[data-tool-key="' + CSS.escape(g.expandedKey) + '"]',
          );
          if (button) {
            const group = target as HTMLElement;
            const top = button.offsetTop,
              bottom = top + button.offsetHeight;
            if (top < group.scrollTop) group.scrollTop = top;
            else if (bottom > group.scrollTop + group.clientHeight)
              group.scrollTop = bottom - group.clientHeight;
          }
        }
        const section = this.node.querySelector(
          "." + side + '-panel [data-panel-zone="' + zone + '"]',
        )!;
        const id = activeTool(host, location),
          view = views.find((v) => v.id === id);
        this.update(
          section.querySelector("header")!,
          view
            ? '<span title="' +
                e(definitions[view.definitionKey]?.pluginName) +
                '">' +
                e(view.title) +
                '</span><button class="sd-icon" data-component-action="collapse" data-key="' +
                e(view.definitionKey) +
                '" data-side="' +
                side +
                '" data-zone="' +
                zone +
                '" aria-label="' +
                ht("components.collapse.2", { value3: e(view.title) }) +
                '">' +
                icon("minus") +
                "</button>"
            : "",
        );
        (section as HTMLElement).dataset.sidebarView = id ?? "";
      }
      const show =
        !document.body.classList.contains("secondary-window") ||
        host.sidebars[side].top.entries.length +
          host.sidebars[side].bottom.entries.length >
          0;
      this.node.style.setProperty(
        "--" + side + "-rail-width",
        show ? "42px" : "0px",
      );
      (rail as HTMLElement).style.visibility = show ? "" : "hidden";
      (rail as HTMLElement).style.padding = show ? "" : "0";
    }
    // Historical unavailable entries without a current slot are imported by the core, not appended here.
    void unavailable;
  }
  widths(): PanelWidths {
    const layout = this.host?.layout ?? { leftWidth: 280, rightWidth: 280 };
    const result: PanelWidths = {
      leftWidth: this.overrides.get("left:width") ?? layout.leftWidth,
      rightWidth: this.overrides.get("right:width") ?? layout.rightWidth,
    };
    if (this.draft?.kind === "width") {
      result[(this.draft.side + "Width") as "leftWidth" | "rightWidth"] =
        this.draft.value;
      result.drag = {
        side: this.draft.side,
        otherWidth: this.draft.otherWidth,
      };
    }
    return result;
  }
  layout(room: number, height: number) {
    const host = this.host;
    if (!host) return panelGeometry(room, this.widths(), false, false, "left");
    const focusedId =
      this.node.ownerDocument.activeElement?.closest<HTMLElement>(
        "[data-view-id]",
      )?.dataset.viewId;
    const viewport = room + ":" + height;
    if (
      this.lastViewport !== undefined &&
      this.lastViewport !== viewport &&
      this.draft
    )
      this.cancel();
    this.lastViewport = viewport;
    const recent = (side: PanelSide) =>
      Math.max(
        0,
        ...(["top", "bottom"] as const).map(
          (zone) =>
            this.views.find((v) => v.id === activeTool(host, { side, zone }))
              ?.lastUsed ?? 0,
        ),
      );
    const focusedLocation = focusedId
      ? dockLocations.find((l) => activeTool(host, l) === focusedId)
      : undefined;
    const priority =
      focusedLocation?.side ??
      this.preferred?.side ??
      (recent("left") >= recent("right") ? "left" : "right");
    const requested = (side: PanelSide) =>
      (["top", "bottom"] as const).some(
        (zone) => !!activeTool(host, { side, zone }),
      );
    const geometry = panelGeometry(
      room,
      this.widths(),
      requested("left"),
      requested("right"),
      priority,
    );
    this.effective.clear();
    for (const side of ["left", "right"] as const) {
      const a = activeTool(host, { side, zone: "top" }),
        b = activeTool(host, { side, zone: "bottom" });
      const last = (id: string | null) =>
        this.views.find((v) => v.id === id)?.lastUsed ?? 0;
      const focusZone =
        focusedId === a ? "top" : focusedId === b ? "bottom" : undefined;
      const priorityZone =
        focusZone ??
        (this.preferred?.side === side
          ? this.preferred.zone
          : last(a) >= last(b)
            ? "top"
            : "bottom");
      const ratio =
        this.draft?.kind === "ratio" && this.draft.side === side
          ? this.draft.value
          : (this.overrides.get(side + ":ratio") ?? host.sidebars[side].ratio);
      const zones = zoneGeometry(
        height,
        geometry[side] && !!a,
        geometry[side] && !!b,
        ratio,
        priorityZone,
      );
      geometry[side] = zones.top || zones.bottom;
      if (!geometry[side])
        geometry[(side + "Width") as "leftWidth" | "rightWidth"] = 0;
      const panel = this.node.querySelector<HTMLElement>(
        "." + side + "-panel",
      )!;
      panel.style.gridTemplateRows =
        zones.top && zones.bottom
          ? "minmax(0," +
            zones.topHeight +
            "px) 6px minmax(0," +
            zones.bottomHeight +
            "px)"
          : "minmax(0,1fr)";
      for (const zone of ["top", "bottom"] as const) {
        const visible = zones[zone];
        this.effective.set(dockKey({ side, zone }), visible);
        const section = panel.querySelector<HTMLElement>(
          '[data-panel-zone="' + zone + '"]',
        )!;
        section.hidden = !visible;
        section.inert = !visible;
        const selected = panel.parentElement?.querySelector<HTMLElement>(
          "." +
            side +
            '-rail [data-tool-key="' +
            CSS.escape(host.sidebars[side][zone].expandedKey ?? "") +
            '"]',
        );
        selected?.toggleAttribute("data-temporarily-hidden", !visible);
      }
      const handle = panel.querySelector<HTMLElement>(
        '[data-sidebar-size="ratio"]',
      )!;
      handle.hidden = !(zones.top && zones.bottom);
      handle.setAttribute(
        "aria-valuenow",
        String(Math.round(zones.ratio * 100)),
      );
      handle.setAttribute("aria-valuemin", String(Math.ceil(zones.min * 100)));
      handle.setAttribute("aria-valuemax", String(Math.floor(zones.max * 100)));
    }
    return geometry;
  }
  slots() {
    return dockLocations
      .filter((l) => this.visible(l))
      .flatMap((l) => {
        const id = this.requested(l),
          slot = this.node.querySelector<HTMLElement>(
            "." +
              l.side +
              '-panel [data-panel-zone="' +
              l.zone +
              '"] .component-slot',
          );
        return id && slot ? [[id, slot] as const] : [];
      });
  }
  dockZones(): DockRect[] {
    if (!this.host) return [];
    const zones: DockRect[] = [];
    for (const location of dockLocations) {
      const { side, zone } = location,
        rail = this.node.querySelector<HTMLElement>("." + side + "-rail")!,
        group = rail.querySelector<HTMLElement>(
          '[data-tool-zone="' + zone + '"]',
        )!;
      const r = group.getBoundingClientRect();
      const tools = [
        ...group.querySelectorAll<HTMLElement>("[data-tool-key]"),
      ].map((button) => ({
        key: button.dataset.toolKey!,
        center: button.getBoundingClientRect().top + button.offsetHeight / 2,
      }));
      const add = (x: number, y: number, width: number, height: number) => {
        if (width > 0 && height > 0)
          zones.push({
            workspaceId: this.workspaceId,
            hostId: this.host!.id,
            revision: this.host!.revision,
            side,
            zone,
            x,
            y,
            width,
            height,
            tools,
          });
      };
      add(r.x, r.y, r.width, r.height);
      const panel = this.node.querySelector<HTMLElement>(
        "." + side + '-panel [data-panel-zone="' + zone + '"]',
      )!;
      if (!panel.hidden) {
        const p = panel.getBoundingClientRect();
        add(p.x, p.y, p.width, 36);
        add(p.x, p.bottom - 18, p.width, 18);
      }
    }
    return zones;
  }
  hit(x: number, y: number, key: string) {
    this.dragPoint = { x, y, key };
    this.scrollDrag();
    const zone = this.dockZones().find(
      (r) => x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height,
    );
    if (!zone) return;
    return {
      side: zone.side,
      zone: zone.zone,
      beforeKey:
        zone.tools.find((t) => t.key !== key && t.center > y)?.key ?? null,
    };
  }
  preview(target?: DockLocation & { beforeKey: string | null }) {
    if (!target) {
      this.dragPoint = undefined;
      if (this.scrollFrame !== undefined)
        cancelAnimationFrame(this.scrollFrame);
      this.scrollFrame = undefined;
    }
    this.node
      .querySelectorAll("[data-tool-drop]")
      .forEach((n) => n.removeAttribute("data-tool-drop"));
    this.node.querySelectorAll(".tool-insertion").forEach((n) => n.remove());
    if (!target) return;
    const group = this.node.querySelector<HTMLElement>(
      "." + target.side + '-rail [data-tool-zone="' + target.zone + '"]',
    )!;
    group.dataset.toolDrop = "true";
    const before = target.beforeKey
      ? group.querySelector<HTMLElement>(
          '[data-tool-key="' + CSS.escape(target.beforeKey) + '"]',
        )
      : undefined;
    const line = document.createElement("span");
    line.className = "tool-insertion";
    line.style.top =
      (before
        ? before.offsetTop
        : Math.max(
            4,
            ...[...group.querySelectorAll<HTMLElement>("[data-tool-key]")].map(
              (n) => n.offsetTop + n.offsetHeight + 3,
            ),
          )) + "px";
    group.append(line);
  }
  private scrollDrag() {
    if (this.scrollFrame !== undefined || !this.dragPoint || this.disposed)
      return;
    this.scrollFrame = requestAnimationFrame(() => {
      this.scrollFrame = undefined;
      const point = this.dragPoint;
      if (!point) return;
      for (const group of this.node.querySelectorAll<HTMLElement>(
        "[data-tool-zone]",
      )) {
        const r = group.getBoundingClientRect();
        if (
          point.x < r.left ||
          point.x >= r.right ||
          point.y < r.top ||
          point.y >= r.bottom
        )
          continue;
        const delta =
          point.y - r.top < 24 ? -6 : r.bottom - point.y < 24 ? 6 : 0;
        if (delta) {
          const before = group.scrollTop;
          group.scrollTop += delta;
          if (group.scrollTop !== before) {
            this.scrollDrag();
            this.schedule();
          }
        }
      }
    });
  }
  private begin(handle: HTMLElement, pointer?: number, origin = 0) {
    if (!this.host) return;
    this.cancel();
    this.cancelDrag();
    const side = handle.dataset.side as PanelSide,
      kind = handle.dataset.sidebarSize as ResizeKind;
    const panel = this.node.querySelector<HTMLElement>("." + side + "-panel")!,
      rect = panel.getBoundingClientRect();
    const width =
      pointer === undefined
        ? (this.overrides.get(side + ":width") ??
          (parseFloat(
            this.node.style.getPropertyValue("--effective-" + side + "-width"),
          ) ||
            rect.width))
        : rect.width;
    this.draft = {
      kind,
      side,
      value:
        kind === "width"
          ? (this.overrides.get(side + ":width") ?? width)
          : (this.overrides.get(side + ":ratio") ??
            this.host.sidebars[side].ratio),
      initial:
        kind === "width"
          ? (this.overrides.get(side + ":width") ?? width)
          : (this.overrides.get(side + ":ratio") ??
            this.host.sidebars[side].ratio),
      otherWidth: this.node
        .querySelector<HTMLElement>(
          "." + (side === "left" ? "right" : "left") + "-panel",
        )!
        .getBoundingClientRect().width,
      handle,
      pointer,
      origin,
      extent: kind === "width" ? rect.width : rect.height - 6,
      hostId: this.host.id,
      revision: this.host.revision,
      focus:
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : undefined,
    };
    handle.focus({ preventScroll: true });
    if (pointer !== undefined) handle.setPointerCapture(pointer);
  }
  private down = (event: PointerEvent) => {
    const handle = (event.target as Element).closest<HTMLElement>(
      "[data-sidebar-size]",
    );
    if (!handle || event.button !== 0 || !event.isPrimary) return;
    event.preventDefault();
    this.begin(
      handle,
      event.pointerId,
      handle.dataset.sidebarSize === "width" ? event.clientX : event.clientY,
    );
    document.body.classList.add("panel-resizing");
  };
  private move = (event: PointerEvent) => {
    const d = this.draft;
    if (!d || d.pointer !== event.pointerId) return;
    if (event.type === "pointermove" && !(event.buttons & 1)) {
      this.cancel();
      return;
    }
    const delta =
      (d.kind === "width" ? event.clientX : event.clientY) - d.origin;
    this.adjust(
      d.initial +
        delta *
          (d.kind === "width"
            ? d.side === "left"
              ? 1
              : -1
            : 1 / Math.max(1, d.extent)),
    );
  };
  private adjust(value: number) {
    const d = this.draft;
    if (!d) return;
    if (d.kind === "width") {
      const rails = ["left", "right"].reduce(
        (n, side) =>
          n +
          this.node.querySelector("." + side + "-rail")!.getBoundingClientRect()
            .width,
        0,
      );
      const centerMinimum = 320;
      const room = this.node.clientWidth - rails - centerMinimum;
      d.value = panelGeometry(
        room,
        {
          ...this.widths(),
          [d.side + "Width"]: value,
          drag: { side: d.side, otherWidth: d.otherWidth },
        },
        this.visible({ side: "left", zone: "top" }) ||
          this.visible({ side: "left", zone: "bottom" }),
        this.visible({ side: "right", zone: "top" }) ||
          this.visible({ side: "right", zone: "bottom" }),
        d.side,
      )[(d.side + "Width") as "leftWidth" | "rightWidth"];
    } else {
      const bounds = zoneGeometry(d.extent + 6, true, true, value, "top");
      d.value = bounds.ratio;
    }
    this.schedule();
  }
  private key = (event: KeyboardEvent) => {
    const handle = (event.target as Element).closest<HTMLElement>(
      "[data-sidebar-size]",
    );
    if (handle) {
      if (event.key === "Escape" && this.draft) {
        event.preventDefault();
        this.cancel();
        return;
      }
      if (event.key === "Enter" && this.draft) {
        event.preventDefault();
        this.finish(true);
        return;
      }
      const keys =
        handle.dataset.sidebarSize === "ratio"
          ? ["ArrowUp", "ArrowDown"]
          : ["ArrowLeft", "ArrowRight"];
      if (![...keys, "Home", "End"].includes(event.key)) return;
      event.preventDefault();
      if (this.draft?.handle !== handle) this.begin(handle);
      const d = this.draft;
      if (!d) return;
      const step = d.kind === "width" ? 10 : 10 / Math.max(1, d.extent);
      this.adjust(
        event.key === "Home"
          ? d.kind === "width"
            ? 160
            : 0.05
          : event.key === "End"
            ? d.kind === "width"
              ? 480
              : 0.95
            : d.value +
              (event.key === keys[1] ? step : -step) *
                (d.kind === "width" && d.side === "right" ? -1 : 1),
      );
      return;
    }
    const group = (event.target as Element).closest<HTMLElement>(
      "[data-tool-zone]",
    );
    if (!group || !["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key))
      return;
    const buttons = [
      ...group.querySelectorAll<HTMLButtonElement>("[data-tool-key]"),
    ];
    if (!buttons.length) return;
    event.preventDefault();
    const index = buttons.indexOf(event.target as HTMLButtonElement);
    buttons[
      event.key === "Home"
        ? 0
        : event.key === "End"
          ? buttons.length - 1
          : (index + (event.key === "ArrowDown" ? 1 : -1) + buttons.length) %
            buttons.length
    ]?.focus();
  };
  private finish(commit: boolean) {
    const d = this.draft;
    if (!d) return;
    this.draft = undefined;
    document.body.classList.remove("panel-resizing");
    if (d.pointer !== undefined && d.handle.hasPointerCapture(d.pointer))
      d.handle.releasePointerCapture(d.pointer);
    if (commit && d.value !== d.initial && !this.disposed) {
      const key = d.side + ":" + d.kind;
      this.overrides.set(key, d.value);
      const promise = this.flight
        .catch(() => {})
        .then(() => {
          if (this.disposed || this.host?.id !== d.hostId) return;
          return this.commit({
            op: "sidebarSize",
            hostId: d.hostId,
            revision: this.host.revision,
            kind: d.kind,
            side: d.side,
            value: d.value,
          });
        })
        .catch((error) => this.notify(String(error)))
        .finally(() => {
          this.pending.delete(promise);
          if (this.overrides.get(key) === d.value) this.overrides.delete(key);
          this.schedule();
        });
      this.flight = promise;
      this.pending.add(promise);
    }
    if (
      d.pointer !== undefined &&
      d.focus?.isConnected &&
      document.activeElement === d.handle
    )
      d.focus.focus({ preventScroll: true });
    this.schedule();
  }
  cancel() {
    this.finish(false);
  }
  async flush() {
    await Promise.all([...this.pending]);
  }
  dispose() {
    this.cancel();
    this.preview();
    this.disposed = true;
    this.events.abort();
  }
}
