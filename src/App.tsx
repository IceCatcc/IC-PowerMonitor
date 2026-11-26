import { useCallback, useEffect, useMemo, useState } from "react";
import { api, isTauri, onDevicesUpdated } from "./api";
import { applyTheme } from "./themes";
import { DeviceCard } from "./components/DeviceCard";
import { DeviceConfigMenu } from "./components/DeviceConfigMenu";
import { DevView } from "./components/DevView";
import { SettingsView } from "./components/SettingsView";
import { BatteryGlyph, GearIcon, GridIcon, InfoIcon, RefreshIcon, TerminalIcon, deviceIcon } from "./components/Icons";
import type { Device, ProviderInfo, Settings } from "./types";

type View = "devices" | "settings" | "dev" | "about";

const DEFAULT_SETTINGS: Settings = {
  pollIntervalSecs: 10,
  theme: "midnight",
  panelEnabled: true,
  panelDevices: [],
  panelAlign: "right",
  panelShowIcon: false,
  panelShowName: true,
  panelSeparator: true,
  panelTwoRows: false,
  panelOffset: 0,
  panelHeight: 0,
  showTrayIcon: true,
  trayStyle: "ring",
  trayShowPercent: true,
  tooltipAllDevices: true,
  closeToTray: true,
  autostart: false,
  startMinimized: false,
  ai: { endpoint: "", apiKey: "", model: "" },
};

export default function App() {
  const [devices, setDevices] = useState<Device[]>([]);
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [providers, setProviders] = useState<ProviderInfo[]>([]);
  const [view, setView] = useState<View>("devices");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [configFor, setConfigFor] = useState<{
    device: Device;
    x: number;
    y: number;
  } | null>(null);

  useEffect(() => {
    let alive = true;
    if (!isTauri()) {
      setError("请在 Tauri 窗口中运行（npm run tauri dev）");
      return;
    }
    api
      .getSettings()
      .then((s) => {
        if (!alive) return;
        setSettings(s);
        applyTheme(s.theme);
        document.documentElement.style.colorScheme = ["nord", "paper"].includes(s.theme)
          ? "light"
          : "dark";
      })
      .catch((e) => setError(String(e)));

    api.listDevices().then((d) => alive && setDevices(d)).catch(() => {});
    api.getProviders().then((p) => alive && setProviders(p)).catch(() => {});

    const off = onDevicesUpdated((d) => setDevices(d));
    return () => {
      alive = false;
      off();
    };
  }, []);

  const update = useCallback(
    (patch: Partial<Settings>) => {
      setSettings((prev) => {
        const next = { ...prev, ...patch };
        if (patch.theme) {
          applyTheme(next.theme);
          document.documentElement.style.colorScheme = ["nord", "paper"].includes(next.theme)
            ? "light"
            : "dark";
        }
        if (isTauri()) {
          api.saveSettings(next).catch((e) => setError(String(e)));
        }
        return next;
      });
    },
    [],
  );

  const togglePin = useCallback(
    (id: string) => {
      const has = settings.panelDevices.includes(id);
      update({
        panelDevices: has
          ? settings.panelDevices.filter((x) => x !== id)
          : [...settings.panelDevices, id],
      });
    },
    [settings.panelDevices, update],
  );

  const refresh = async () => {
    if (!isTauri()) return;
    setBusy(true);
    try {
      await api.refresh();
      await new Promise((r) => setTimeout(r, 600));
      setDevices(await api.listDevices());
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const stats = useMemo(() => {
    const online = devices.filter((d) => d.battery?.level != null);
    return { online: online.length, total: devices.length };
  }, [devices]);

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">
          <span className="brand-mark">
            <BatteryGlyph size={20} />
          </span>
          <span className="brand-text">
            <b>电量监控</b>
            <em>Peripheral Battery</em>
          </span>
        </div>

        <nav>
          <button
            type="button"
            className={view === "devices" ? "nav-item active" : "nav-item"}
            onClick={() => setView("devices")}
          >
            <GridIcon size={17} /> 设备
            <span className="nav-count">{stats.total}</span>
          </button>
          <button
            type="button"
            className={view === "settings" ? "nav-item active" : "nav-item"}
            onClick={() => setView("settings")}
          >
            <GearIcon size={17} /> 设置
          </button>
          <button
            type="button"
            className={view === "dev" ? "nav-item active" : "nav-item"}
            onClick={() => setView("dev")}
          >
            <TerminalIcon size={17} /> 开发者
          </button>
          <button
            type="button"
            className={view === "about" ? "nav-item active" : "nav-item"}
            onClick={() => setView("about")}
          >
            <InfoIcon size={17} /> 关于
          </button>
        </nav>

        <div className="sidebar-foot">
          <span className="muted small">v0.1.0</span>
        </div>
      </aside>

      <main className="main">
        <header className="topbar">
          <div>
            <h1>
              {view === "devices"
                ? "外设电量"
                : view === "settings"
                  ? "设置"
                  : view === "dev"
                    ? "开发者"
                    : "关于"}
            </h1>
            <p className="sub">
              {view === "devices"
                ? `已发现 ${stats.total} 台设备 · ${stats.online} 台可读电量`
                : view === "settings"
                  ? "所有更改即时生效并保存"
                  : view === "dev"
                    ? "AI 适配器生成 · HID 协议调试"
                    : "通用接口 + 适配器架构"}
            </p>
          </div>
          {view === "devices" && (
            <button type="button" className="btn" onClick={refresh} disabled={busy}>
              <RefreshIcon size={16} className={busy ? "spin" : ""} />
              {busy ? "刷新中" : "刷新"}
            </button>
          )}
        </header>

        {error && <div className="banner">{error}</div>}

        <div className="content">
          {view === "devices" && (
            <>
              {devices.length === 0 ? (
                <div className="empty">
                  <div className="empty-icon">
                    <BatteryGlyph size={34} />
                  </div>
                  <h3>尚未发现外设</h3>
                  <p>连接鼠标、键盘或耳机后点击刷新。有线设备需支持 HID 电量上报。</p>
                </div>
              ) : (
                <div className="grid">
                  {devices.map((d) => (
                    <DeviceCard
                      key={d.id}
                      device={d}
                      pinned={settings.panelDevices.includes(d.id)}
                      onTogglePin={togglePin}
                      onConfigure={(device, x, y) => setConfigFor({ device, x, y })}
                    />
                  ))}
                </div>
              )}
            </>
          )}

          {view === "settings" && (
            <SettingsView settings={settings} devices={devices} onChange={update} />
          )}

          {configFor && (
            <DeviceConfigMenu
              device={configFor.device}
              x={configFor.x}
              y={configFor.y}
              onClose={() => setConfigFor(null)}
            />
          )}

          {view === "dev" && <DevView settings={settings} onChange={update} />}

          {view === "about" && (
            <div className="settings">
              <section className="panel">
                <div className="panel-head">
                  <h2>架构</h2>
                  <p>
                    设备枚举与电量读取通过统一接口抽象；每个品牌/型号以适配器形式接入，
                    按优先级仲裁，品牌协议优先于通用协议。
                  </p>
                </div>
                <div className="arch">
                  {["Provider 枚举/读取", "Registry 仲裁去重", "Monitor 轮询推送", "前端 / 托盘"].map(
                    (s, i) => (
                      <div className="arch-step" key={s}>
                        <span className="arch-idx">{i + 1}</span>
                        <span>{s}</span>
                      </div>
                    ),
                  )}
                </div>
              </section>

              <section className="panel">
                <div className="panel-head">
                  <h2>已注册数据源</h2>
                  <p>数字越小优先级越高，品牌适配器会先于通用协议尝试。</p>
                </div>
                <ul className="provider-list">
                  {providers.length === 0 && <li className="muted">暂无</li>}
                  {providers.map((p) => (
                    <li key={p.id}>
                      <span className="prov-id">{p.id}</span>
                      <span className="prov-name">{p.name}</span>
                      <span className="prov-prio">{p.priority}</span>
                    </li>
                  ))}
                </ul>
              </section>

              <section className="panel">
                <div className="panel-head">
                  <h2>设备类型支持</h2>
                </div>
                <div className="kind-row">
                  {(["mouse", "keyboard", "headset", "gamepad", "speaker", "pen"] as const).map(
                    (k) => (
                      <span className="kind-chip" key={k}>
                        {deviceIcon(k, 15)}
                        {
                          {
                            mouse: "鼠标",
                            keyboard: "键盘",
                            headset: "耳机",
                            gamepad: "手柄",
                            speaker: "音箱",
                            pen: "触控笔",
                          }[k]
                        }
                      </span>
                    ),
                  )}
                </div>
              </section>

              <section className="panel">
                <div className="panel-head">
                  <h2>开发者信息</h2>
                  <p>开源地址与维护者。</p>
                </div>
                <dl className="about-info">
                  <dt>开发者</dt>
                  <dd>IceCatcc</dd>
                  <dt>Git 仓库</dt>
                  <dd>
                    <a
                      href="https://github.com/IceCatcc/IC-PowerMonitor"
                      target="_blank"
                      rel="noreferrer"
                    >
                      https://github.com/IceCatcc/IC-PowerMonitor
                    </a>
                  </dd>
                </dl>
              </section>
            </div>
          )}
        </div>
      </main>
    </div>
  );
}
