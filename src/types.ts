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
  autostart: boolean;
}

export interface ProviderInfo {
  id: string;
  name: string;
  priority: number;
}

export const transportLabel = (t: Transport): string =>
  ({
    usb: "有线",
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
export const levelTone = (level: number | null | undefined, _charging = false): string => {
  if (level === null || level === undefined) return "unknown";
  // 100~30 绿，30~10 黄，10 以下红
  if (level >= 30) return "good";
  if (level >= 10) return "warn";
  return "low";
};

export interface CapabilityOption {
  value: number;
  label: string;
}

/** 设备可配置项（由适配器声明，UI 动态生成） */
export interface DeviceCapability {
  id: string;
  label: string;
  kind: "slider" | "select";
  min: number;
  max: number;
  step: number;
  unit: string;
  options: CapabilityOption[];
  default: number;
}

export interface DeviceCapsInfo {
  caps: DeviceCapability[];
  values: Record<string, number>;
}
