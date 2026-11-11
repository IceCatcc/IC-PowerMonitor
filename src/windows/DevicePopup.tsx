import { useEffect, useMemo, useRef, useState } from "react";
import { api, onDevicesUpdated, onSettingsChanged } from "../api";
import { applyTheme } from "../themes";
import { deviceIcon } from "../components/Icons";
import { kindLabel, levelTone, type Device } from "../types";

/** 悬浮完整列表：贴在任务栏面板正上方。 */
export default function DevicePopup() {
  const [devices, setDevices] = useState<Device[]>([]);
  const [theme, setTheme] = useState("midnight");
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    document.body.classList.add("tb-transparent");
    api
      .getSettings()
      .then((s) => {
        setTheme(s.theme);
        applyTheme(s.theme);
      })
      .catch(() => {});
    api.listDevices().then(setDevices).catch(() => {});

    const offDevices = onDevicesUpdated(setDevices);
    const offSettings = onSettingsChanged((s) => {
      setTheme(s.theme);
      applyTheme(s.theme);
    });
    return () => {
      offDevices();
      offSettings();
    };
  }, []);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const report = () => {
      const h = el.getBoundingClientRect().height;
      if (h > 0) void api.setPopupHeight(h);
    };
    report();
    const ro = new ResizeObserver(report);
    ro.observe(el);
    return () => ro.disconnect();
  }, [devices, theme]);

  const list = useMemo(
    () =>
      [...devices].sort((a, b) => {
        const la = a.battery?.level ?? 999;
        const lb = b.battery?.level ?? 999;
        return la - lb;
      }),
    [devices],
  );

  return (
    <div className="pop-wrap">
      <div className="pop-card" ref={ref}>
        <header className="pop-head">
          <span>外设电量</span>
          <em>{list.length} 台</em>
        </header>
        <ul className="pop-list">
          {list.map((d) => {
            const level = d.battery?.level ?? null;
            const tone = levelTone(level, d.battery?.charging ?? false);
            return (
              <li key={d.id}>
                <span className={`pop-ico tone-${tone}`}>{deviceIcon(d.kind, 14)}</span>
                <span className="pop-main">
                  <b>{d.name}</b>
                  <em>{kindLabel(d.kind)}</em>
                </span>
                <span className={`pop-lv tone-${tone}`}>
                  {level === null ? "--" : level}
                  {level !== null && <i>%</i>}
                </span>
                <span className="pop-bar">
                  <i className={`tone-${tone}`} style={{ width: `${level ?? 0}%` }} />
                </span>
              </li>
            );
          })}
          {list.length === 0 && <li className="pop-empty">未发现外设</li>}
        </ul>
      </div>
    </div>
  );
}
