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
  ai: AiSettings;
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

// ---------------- AI 适配器生成 ----------------

export interface AiSettings {
  endpoint: string;
  apiKey: string;
  model: string;
}

/** 同一设备的一个 HID 接口（通道选择交给 AI，不在界面暴露） */
export interface AiProbeChannel {
  usagePage: string;
  inLen: number;
  outLen: number;
  transport: string;
}

/** 本机 HID 设备（已按 VID:PID 合并多个接口） */
export interface AiProbeHid {
  name: string;
  vid: string;
  pid: string;
  transport: string;
  channels: AiProbeChannel[];
}

/** 已连接 BLE 设备及其 GATT 服务树 */
export interface AiProbeBle {
  name: string;
  id: string;
  services: {
    service: string;
    hint: string | null;
    characteristics: string[];
  }[];
}

export interface AiProbeData {
  hid: AiProbeHid[];
  ble: AiProbeBle[];
  adapters: string[];
}

export interface AiReading {
  device: string;
  transport: string;
  level: number | null;
  charging: boolean | null;
  voltage: number | null;
}

export interface AiGenerateResult {
  script: string;
  id: string;
  name: string;
  priority: number;
  source: string;
  readings: AiReading[];
  attempts: number;
  error: string | null;
}

export interface AiApplyResult {
  id: string;
  replaced: boolean;
  providers: string[];
}
