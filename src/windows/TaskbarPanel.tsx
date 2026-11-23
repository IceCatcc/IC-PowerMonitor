import { useEffect, useMemo, useRef, useState } from "react";
import { api, onDevicesUpdated, onSettingsChanged } from "../api";
import { applyTheme } from "../themes";
import { deviceIcon, BoltIcon } from "../components/Icons";
import { levelTone, type Device, type Settings } from "../types";

/** 任务栏面板：紧凑横排，宽度自动贴合内容，交互上只负责唤起悬浮列表。 */
export default function TaskbarPanel() {
  const [devices, setDevices] = useState<Device[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    document.body.classList.add("tb-transparent");
    api
      .getSettings()
      .then((s) => {
        setSettings(s);
        applyTheme(s.theme);
        document.documentElement.style.colorScheme = ["nord", "paper"].includes(s.theme)
          ? "light"
          : "dark";
      })
      .catch(() => {});
    api.listDevices().then(setDevices).catch(() => {});
    const offDevices = onDevicesUpdated(setDevices);
    const offSettings = onSettingsChanged((s) => {
      setSettings(s);
      applyTheme(s.theme);
    });
    return () => {
      offDevices();
      offSettings();
    };
  }, []);

  // 内容尺寸变化 → 告诉 Rust 调整窗口宽度
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const report = () => {
      // scrollWidth 才是内容真实宽度；窗口变窄时 getBoundingClientRect 会被裁剪值骗到
      const w = el.scrollWidth;
      if (w > 0) void api.setPanelWidth(w);
    };
    report();
    const ro = new ResizeObserver(report);
    ro.observe(el);
    return () => ro.disconnect();
  }, [devices, settings]);

  const shown = useMemo(() => {
    if (!settings) return [];
    if (settings.panelDevices.length === 0) return devices.slice(0, 6);
    return settings.panelDevices
      .map((id) => devices.find((d) => d.id === id))
      .filter((d): d is Device => Boolean(d))
      .slice(0, 6);
  }, [devices, settings]);

  const shortName = (name: string) => {
    const base = name.split(/[-_|(]/)[0].trim();
    return base.length > 9 ? `${base.slice(0, 9)}…` : base || name;
  };

  if (!settings || shown.length === 0) {
    return (
      <div className="tb-wrap">
        <div className="tb-panel tb-empty" ref={ref}>
          <span>电量</span>
        </div>
      </div>
    );
  }

  return (
    <div className="tb-wrap">
      <div className={settings.panelTwoRows ? "tb-panel tb-cols" : "tb-panel"} ref={ref}>
        {shown.map((d, i) => {
          const level = d.battery?.level ?? null;
          const tone = levelTone(level, d.battery?.charging ?? false);
          return (
            <span className="tb-item" key={d.id}>
              {i > 0 && settings.panelSeparator && <i className="tb-sep" />}
              {settings.panelShowIcon && (
                <span className={`tb-ico tone-${tone}`}>
                  {deviceIcon(d.kind, 12)}
                  {d.battery?.charging && <BoltIcon size={9} className="tb-bolt" />}
                </span>
              )}
              {settings.panelShowName && <span className="tb-name">{shortName(d.name)}</span>}
              <span className={`tb-lv tone-${tone}`}>
                {level === null ? "--" : level}
                {level !== null && <em>%</em>}
              </span>
            </span>
          );
        })}
      </div>
    </div>
  );
}
