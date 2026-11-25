import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AiApplyResult,
  AiGenerateResult,
  AiProbeData,
  Device,
  DeviceCapsInfo,
  ProviderInfo,
  Settings,
} from "./types";

export const api = {
  listDevices: () => invoke<Device[]>("list_devices"),
  refresh: () => invoke<void>("refresh_devices"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  getProviders: () => invoke<ProviderInfo[]>("get_providers"),
  showMainWindow: () => invoke<void>("show_main_window"),

  // 任务栏面板
  setPanelWidth: (width: number) => invoke<void>("set_panel_width", { width }),
  setPopupHeight: (height: number) => invoke<void>("set_popup_height", { height }),
  showPopup: () => invoke<void>("show_device_popup"),
  hidePopup: () => invoke<void>("hide_device_popup"),
  scheduleHidePopup: () => invoke<void>("schedule_hide_popup"),
  cancelHidePopup: () => invoke<void>("cancel_hide_popup"),
  togglePanel: () => invoke<boolean>("toggle_taskbar_panel"),
  showPanelMenu: () => invoke<void>("show_panel_menu"),
  panelMenuAction: (action: string) => invoke<void>("panel_menu_action", { action }),
  hidePanelMenu: () => invoke<void>("hide_panel_menu"),
  deviceCapabilities: (id: string) => invoke<DeviceCapsInfo>("device_capabilities", { id }),
  setDeviceCapability: (id: string, capId: string, value: number) =>
    invoke<boolean>("set_device_capability", { id, capId, value }),
  hidEndpoints: () => invoke<HidEndpoint[]>("hid_endpoints"),
  hidExchange: (args: {
    path: string;
    frames: string[];
    readLen: number;
    timeoutMs: number;
    gapMs: number;
    maxFrames: number;
  }) => invoke<DebugExchange[]>("hid_exchange", args),
  setMenuHeight: (height: number) => invoke<void>("set_menu_height", { height }),

  // AI 适配器生成
  aiCollect: () => invoke<AiProbeData>("ai_collect"),
  aiGenerate: (args: {
    target: string;
    note: string;
    feedback?: string;
    previousScript?: string;
  }) => invoke<AiGenerateResult>("ai_generate", { args }),
  aiApply: (script: string) => invoke<AiApplyResult>("ai_apply", { script }),
  aiSkillDoc: () => invoke<string>("ai_skill_doc"),
};

/** 订阅设备变更。返回取消订阅函数。 */
export function onDevicesUpdated(cb: (devices: Device[]) => void) {
  const un = listen<Device[]>("devices://updated", (e) => cb(e.payload));
  return () => {
    void un.then((f) => f());
  };
}

/** 订阅设置变更（主题/面板设备等），独立窗口据此实时刷新。 */
export function onSettingsChanged(cb: (settings: Settings) => void) {
  const un = listen<Settings>("settings://changed", (e) => cb(e.payload));
  return () => {
    void un.then((f) => f());
  };
}

export const isTauri = (): boolean => "__TAURI_INTERNALS__" in window;

export interface HidEndpoint {
  path: string;
  name: string;
  vid: number;
  pid: number;
  usagePage: number;
  usage: number;
  inLen: number;
  outLen: number;
  featureLen: number;
}

export interface DebugExchange {
  request: number[];
  responses: number[][];
  error: string | null;
}
