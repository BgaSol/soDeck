import type { Context } from "./workspaces";
export type PanelSide = "left" | "right";
export type PanelZone = "top" | "bottom";
export interface DockLocation {
  side: PanelSide;
  zone: PanelZone;
}
export const dockLocations: DockLocation[] = [
  { side: "left", zone: "top" },
  { side: "left", zone: "bottom" },
  { side: "right", zone: "top" },
  { side: "right", zone: "bottom" },
];
export const dockKey = (l: DockLocation) => l.side + ":" + l.zone;
export interface ToolSlot {
  definitionKey: string;
  viewId: string | null;
}
export interface ToolGroup {
  entries: ToolSlot[];
  expandedKey: string | null;
}
export interface SidePanel {
  top: ToolGroup;
  bottom: ToolGroup;
  ratio: number;
}
export type CenterNode =
  | { type: "group"; groupId: string }
  | {
      type: "split";
      id: string;
      axis: "x" | "y";
      ratio: number;
      first: CenterNode;
      second: CenterNode;
    };
export interface ViewGroup {
  id: string;
  viewIds: string[];
  activeViewId: string | null;
  explicitEmpty: boolean;
}
export interface WorkbenchHost {
  id: string;
  center: CenterNode;
  groups: Record<string, ViewGroup>;
  sidebars: Record<PanelSide, SidePanel>;
  layout: { leftWidth: number; rightWidth: number };
  dialogs?: string[];
  focusedGroupId: string;
  zoomGroupId: string | null;
  revision: number;
}
export interface Definition {
  createActionId?: string;
  iconUrl?: string | null;
  key: string;
  id: string;
  pluginId: string;
  pluginName: string;
  pluginInstanceId: string;
  title: string;
  icon: string;
  container: string;
  instancePolicy: string;
  entry: string;
  available: boolean;
}
export interface View {
  endedTarget?: { name: string; host: string; port: number; username?: string };
  resourceKey?: string;
  id: string;
  definitionKey: string;
  pluginInstanceId: string;
  context: Context;
  title: string;
  dirty: boolean;
  busy: boolean;
  error?: string;
  lastUsed: number;
  uiRequested?: boolean;
}
export interface ToolEntry {
  key: string;
  viewId: string | null;
  location:
    | ({
        windowId: string;
        hostId: string;
        order?: number;
        groupId?: string;
      } & Partial<DockLocation>)
    | null;
  active: boolean;
  pinned: boolean;
  available: boolean;
}
export const activeTool = (h: WorkbenchHost, l: DockLocation) => {
  const g = h.sidebars[l.side][l.zone];
  return (
    g.entries.find((e) => e.definitionKey === g.expandedKey)?.viewId ?? null
  );
};
export const toolLocation = (h: WorkbenchHost, key: string) =>
  dockLocations.find((l) =>
    h.sidebars[l.side][l.zone].entries.some((e) => e.definitionKey === key),
  );
export const sidebarViewIds = (h: WorkbenchHost) =>
  dockLocations.flatMap((l) =>
    h.sidebars[l.side][l.zone].entries.flatMap((e) =>
      e.viewId ? [e.viewId] : [],
    ),
  );
