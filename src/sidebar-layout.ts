import type { PanelSide, PanelZone } from "./workbench-model";
export type { PanelSide } from "./workbench-model";
export interface PanelWidths {
  leftWidth: number;
  rightWidth: number;
  drag?: { side: PanelSide; otherWidth: number };
}
export interface PanelGeometry {
  left: boolean;
  right: boolean;
  leftWidth: number;
  rightWidth: number;
}
export function panelGeometry(
  room: number,
  widths: PanelWidths,
  left: boolean,
  right: boolean,
  priority: PanelSide,
): PanelGeometry {
  room = Math.max(0, Math.floor(room));
  if (room < 160) left = right = false;
  else if (left && right && room < 320) {
    left = priority === "left";
    right = !left;
  }
  const clamp = (value: number, max: number) =>
    Math.max(160, Math.min(480, max, Math.round(value)));
  let leftWidth = left ? clamp(widths.leftWidth, room) : 0;
  let rightWidth = right ? clamp(widths.rightWidth, room) : 0;
  if (left && right) {
    if (widths.drag?.side === "left") {
      rightWidth = clamp(widths.drag.otherWidth, room - 160);
      leftWidth = clamp(widths.leftWidth, room - rightWidth);
    } else if (widths.drag?.side === "right") {
      leftWidth = clamp(widths.drag.otherWidth, room - 160);
      rightWidth = clamp(widths.rightWidth, room - leftWidth);
    } else if (priority === "left") {
      leftWidth = clamp(widths.leftWidth, room - 160);
      rightWidth = clamp(widths.rightWidth, room - leftWidth);
    } else {
      rightWidth = clamp(widths.rightWidth, room - 160);
      leftWidth = clamp(widths.leftWidth, room - rightWidth);
    }
  }
  return { left, right, leftWidth, rightWidth };
}

export const sidebarMinimumHeight = 180,
  sidebarDivider = 6;
export function zoneGeometry(
  height: number,
  top: boolean,
  bottom: boolean,
  ratio: number,
  priority: PanelZone,
) {
  height = Math.max(0, Math.floor(height));
  if (height < sidebarMinimumHeight) top = bottom = false;
  else if (
    top &&
    bottom &&
    height < 2 * sidebarMinimumHeight + sidebarDivider
  ) {
    top = priority === "top";
    bottom = !top;
  }
  const room = Math.max(0, height - sidebarDivider),
    min = room > 0 ? Math.max(0.05, sidebarMinimumHeight / room) : 0.5,
    max = room > 0 ? Math.min(0.95, 1 - sidebarMinimumHeight / room) : 0.5;
  const effective = min <= max ? Math.max(min, Math.min(max, ratio)) : 0.5;
  return {
    top,
    bottom,
    topHeight: top ? (bottom ? room * effective : height) : 0,
    bottomHeight: bottom ? (top ? room * (1 - effective) : height) : 0,
    ratio: effective,
    min,
    max,
  };
}
