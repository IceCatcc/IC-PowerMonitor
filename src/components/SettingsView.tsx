import { THEMES } from "../themes";
import { deviceIcon } from "./Icons";
import type { Device, PanelAlign, Settings, TrayStyle } from "../types";

interface Props {
  settings: Settings;
  devices: Device[];
  onChange: (patch: Partial<Settings>) => void;
}

const STYLES: { id: TrayStyle; name: string; desc: string }[] = [
  { id: "ring", name: "环形", desc: "圆环进度 + 可选数字" },
  { id: "number", name: "数字", desc: "大号百分比" },
  { id: "bar", name: "电池", desc: "横向电量条" },
];

const ALIGNS: { id: PanelAlign; name: string }[] = [
  { id: "right", name: "靠右（通知区左侧）" },
  { id: "center", name: "居中" },
  { id: "left", name: "靠左（开始按钮右侧）" },
];

const INTERVALS = [5, 10, 15, 30, 60, 120];

export function SettingsView({ settings, devices, onChange }: Props) {
  const picked = settings.panelDevices;

  const toggleDevice = (id: string) => {
    onChange({
      panelDevices: picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id],
    });
  };

  const move = (id: string, dir: -1 | 1) => {
    const idx = picked.indexOf(id);
    if (idx < 0) return;
    const next = [...picked];
    const target = idx + dir;
    if (target < 0 || target >= next.length) return;
    [next[idx], next[target]] = [next[target], next[idx]];
    onChange({ panelDevices: next });
  };

  return (
    <div className="settings">
      <section className="panel">
        <div className="panel-head">
          <h2>外观主题</h2>
          <p>主界面、任务栏面板与悬浮列表共用一套配色。</p>
        </div>
        <div className="theme-grid">
          {THEMES.map((t) => (
            <button
              key={t.id}
              type="button"
              className={`theme-card ${settings.theme === t.id ? "active" : ""}`}
              onClick={() => onChange({ theme: t.id })}
            >
              <span className="theme-swatch">
                {t.swatch.map((c) => (
                  <i key={c} style={{ background: c }} />
                ))}
              </span>
              <span className="theme-name">{t.name}</span>
              <span className="theme-hint">{t.hint}</span>
            </button>
          ))}
        </div>
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>任务栏面板</h2>
          <p>在任务栏上常驻一块电量面板，鼠标悬浮可展开完整列表。</p>
        </div>

        <label className="switch-row">
          <span>
            <b>启用任务栏面板</b>
            <em>关闭后仅保留托盘图标</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.panelEnabled}
            onChange={(e) => onChange({ panelEnabled: e.target.checked })}
          />
        </label>

        <div className="field">
          <span className="field-label">面板位置</span>
          <div className="seg-row">
            {ALIGNS.map((a) => (
              <button
                key={a.id}
                type="button"
                className={settings.panelAlign === a.id ? "seg active" : "seg"}
                onClick={() => onChange({ panelAlign: a.id })}
              >
                {a.name}
              </button>
            ))}
          </div>
        </div>

        <label className="switch-row">
          <span>
            <b>显示设备图标</b>
            <em>按设备类型显示鼠标 / 键盘 / 耳机图标</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.panelShowIcon}
            onChange={(e) => onChange({ panelShowIcon: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <span>
            <b>显示设备名称</b>
            <em>关闭后只显示电量数字，面板更紧凑</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.panelShowName}
            onChange={(e) => onChange({ panelShowName: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <span>
            <b>设备之间显示分隔线</b>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.panelSeparator}
            onChange={(e) => onChange({ panelSeparator: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <span>
            <b>双行排列</b>
            <em>每列两台，设备多时更省任务栏宽度</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.panelTwoRows}
            onChange={(e) => onChange({ panelTwoRows: e.target.checked })}
          />
        </label>

        <div className="device-picker">
          <div className="picker-head">
            <b>面板设备（{picked.length}）</b>
            {picked.length > 0 && (
              <button type="button" className="link" onClick={() => onChange({ panelDevices: [] })}>
                清空（显示全部）
              </button>
            )}
          </div>
          {devices.length === 0 && <p className="muted">暂未发现外设</p>}
          <ul>
            {devices.map((d) => {
              const checked = picked.includes(d.id);
              const order = picked.indexOf(d.id);
              return (
                <li key={d.id} className={checked ? "on" : ""}>
                  <label>
                    <input type="checkbox" checked={checked} onChange={() => toggleDevice(d.id)} />
                    <span className="picker-icon">{deviceIcon(d.kind, 16)}</span>
                    <span className="picker-name">{d.name}</span>
                    <span className="picker-level">
                      {d.battery?.level != null ? `${d.battery.level}%` : "--"}
                    </span>
                  </label>
                  {checked && (
                    <span className="picker-order">
                      <button type="button" onClick={() => move(d.id, -1)} disabled={order <= 0}>
                        ↑
                      </button>
                      <button
                        type="button"
                        onClick={() => move(d.id, 1)}
                        disabled={order >= picked.length - 1}
                      >
                        ↓
                      </button>
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
          <p className="hint-line">未勾选任何设备时，面板自动显示全部外设（最多 6 台）。</p>
        </div>
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>托盘图标</h2>
          <p>通知区的一个入口图标，显示当前最低电量设备。</p>
        </div>

        <label className="switch-row">
          <span>
            <b>显示托盘图标</b>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.showTrayIcon}
            onChange={(e) => onChange({ showTrayIcon: e.target.checked })}
          />
        </label>

        <div className="style-row">
          {STYLES.map((s) => (
            <button
              key={s.id}
              type="button"
              className={`style-card ${settings.trayStyle === s.id ? "active" : ""}`}
              onClick={() => onChange({ trayStyle: s.id })}
            >
              <span className={`style-preview preview-${s.id}`} />
              <span>
                <b>{s.name}</b>
                <em>{s.desc}</em>
              </span>
            </button>
          ))}
        </div>

        <label className="switch-row">
          <span>
            <b>图标内显示百分比</b>
            <em>环形样式下数字显示在圆心</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.trayShowPercent}
            onChange={(e) => onChange({ trayShowPercent: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <span>
            <b>悬浮提示显示完整列表</b>
            <em>同时影响任务栏面板的悬浮展开</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.tooltipAllDevices}
            onChange={(e) => onChange({ tooltipAllDevices: e.target.checked })}
          />
        </label>
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>采集与行为</h2>
          <p>
            轮询间隔越短越实时，功耗与占用也越高。
            <b>该间隔全局生效</b>，主界面与任务栏面板都按此节奏刷新。
          </p>
        </div>

        <div className="seg-row">
          {INTERVALS.map((s) => (
            <button
              key={s}
              type="button"
              className={settings.pollIntervalSecs === s ? "seg active" : "seg"}
              onClick={() => onChange({ pollIntervalSecs: s })}
            >
              {s}s
            </button>
          ))}
        </div>

        <label className="switch-row">
          <span>
            <b>关闭窗口时最小化到托盘</b>
            <em>从托盘图标可随时唤回主界面</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.closeToTray}
            onChange={(e) => onChange({ closeToTray: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <span>
            <b>开机自动启动</b>
            <em>登录后随系统启动，最小化到托盘</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.autostart}
            onChange={(e) => onChange({ autostart: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <span>
            <b>启动时隐藏主界面</b>
            <em>只保留任务栏面板与托盘图标</em>
          </span>
          <input
            type="checkbox"
            className="switch"
            checked={settings.startMinimized}
            onChange={(e) => onChange({ startMinimized: e.target.checked })}
          />
        </label>
      </section>
    </div>
  );
}
