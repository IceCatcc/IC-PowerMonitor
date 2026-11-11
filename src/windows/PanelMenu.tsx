import { useEffect, useRef, useState } from "react";
import { api, onSettingsChanged } from "../api";
import { applyTheme } from "../themes";

interface Item {
  id?: string;
  label?: string;
  danger?: boolean;
  sep?: boolean;
}

const ITEMS: Item[] = [
  { id: "panel-open", label: "打开主界面" },
  { id: "panel-refresh", label: "立即刷新" },
  { id: "panel-settings", label: "设置…" },
  { sep: true },
  { id: "panel-hide", label: "隐藏任务栏面板" },
  { id: "panel-quit", label: "退出", danger: true },
];

/** 面板右键菜单（独立小窗口，跟随主题）。 */
export default function PanelMenu() {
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
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") void api.hidePanelMenu();
    };
    // 菜单窗口可获焦：失焦 = 点了外面，等同于原生菜单行为
    const onBlur = () => void api.hidePanelMenu();
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", onBlur);
    const offSettings = onSettingsChanged((s) => {
      setTheme(s.theme);
      applyTheme(s.theme);
    });
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", onBlur);
      offSettings();
    };
  }, []);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const report = () => {
      const h = el.scrollHeight;
      if (h > 0) void api.setMenuHeight(h + 8);
    };
    report();
    const ro = new ResizeObserver(report);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  return (
    <div className="pm-wrap">
      <div className="pm-card" data-theme={theme} ref={ref}>
        {ITEMS.map((it, i) =>
          it.sep ? (
            <i className="pm-sep" key={`sep-${i}`} />
          ) : (
            <button
              key={it.id}
              type="button"
              className={`pm-item ${it.danger ? "danger" : ""}`}
              onClick={() => void api.panelMenuAction(it.id!)}
            >
              {it.label}
            </button>
          ),
        )}
      </div>
    </div>
  );
}
