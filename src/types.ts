export type DeviceKind = "mouse" | "keyboard" | "headset" | "gamepad" | "speaker" | "pen" | "other";

export type Transport = "usb" | "bluetooth" | "bluetoothLe" | "wireless2g4" | "unknown";

export type TrayStyle = "ring" | "number" | "bar";

export type PanelAlign = "right" | "center" | "left";

export interface BatteryInfo {
  level: number | null;
  charging: boolean | null;
  voltageMv: number | null;
  updatedAt: number;
  source: string;
}

export interface Device {
  id: string;
  name: string;
  kind: DeviceKind;
  transport: Transport;
  vendor: string | null;
  model: string | null;
  online: boolean;
  battery: BatteryInfo | null;
  provider: string;
}

export interface Settings {
  pollIntervalSecs: number;
  theme: string;
  panelEnabled: boolean;
  panelDevices: string[];
  panelAlign: PanelAlign;
  panelShowIcon: boolean;
  panelShowName: boolean;
  panelSeparator: boolean;
  panelTwoRows: boolean;
  panelOffset: number;
  panelHeight: number;
  showTrayIcon: boolean;
  trayStyle: TrayStyle;
  trayShowPercent: boolean;
  tooltipAllDevices: boolean;
  closeToTray: boolean;
  startMinimized: boolean;
}

export interface ProviderInfo {
  id: string;
  name: string;
  priority: number;
}

export const transportLabel = (t: Transport): string =>
  ({
    usb: "USB",
    bluetooth: "蓝牙",
    bluetoothLe: "BLE",
    wireless2g4: "2.4G",
    unknown: "未知",
  })[t] ?? "未知";

export const kindLabel = (k: DeviceKind): string =>
  ({
    mouse: "鼠标",
    keyboard: "键盘",
    headset: "耳机",
    gamepad: "手柄",
    speaker: "音箱",
    pen: "触控笔",
    other: "外设",
  })[k] ?? "外设";

/** 电量色调，与卡片/面板统一 */
export const levelTone = (level: number | null | undefined, charging = false): string => {
  if (level === null || level === undefined) return "unknown";
  if (charging) return "charging";
  if (level >= 60) return "good";
  if (level >= 30) return "warn";
  return "low";
};
