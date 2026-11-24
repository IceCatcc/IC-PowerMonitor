import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import type { Device, DeviceCapsInfo } from "../types";

interface Props {
  device: Device;
  x: number;
  y: number;
  onClose: () => void;
}

/** 设备卡片右键设置面板：能力项由适配器声明，UI 动态生成。 */
export function DeviceConfigMenu({ device, x, y, onClose }: Props) {
  const [info, setInfo] = useState<DeviceCapsInfo | null>(null);
  const [values, setValues] = useState<Record<string, number>>({});
  const [note, setNote] = useState<string | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x, y });

  useEffect(() => {
    let alive = true;
    api
      .deviceCapabilities(device.id)
      .then((r) => {
        if (!alive) return;
        const init: Record<string, number> = { ...r.values };
        for (const c of r.caps) {
          if (init[c.id] === undefined) init[c.id] = c.default;
        }
        setInfo(r);
        setValues(init);
      })
      .catch(() => alive && setInfo({ caps: [], values: {} }));
    return () => {
      alive = false;
    };
  }, [device.id]);

  // 出界钳制 + 点外部 / ESC 关闭
  useEffect(() => {
    const el = ref.current;
    if (el) {
      const r = el.getBoundingClientRect();
      setPos({
        x: Math.max(8, Math.min(x, window.innerWidth - r.width - 8)),
        y: Math.max(8, Math.min(y, window.innerHeight - r.height - 8)),
      });
    }
    const onDown = (e: MouseEvent) => {
      if (el && !el.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [onClose]);

  const commit = async (capId: string, value: number) => {
    setValues((v) => ({ ...v, [capId]: value }));
    const applied = await api
      .setDeviceCapability(device.id, capId, value)
      .catch(() => false);
    setNote(applied ? "已下发到设备" : "已保存（下发待适配器支持）");
    window.setTimeout(() => setNote(null), 2000);
  };

  return (
    <div className="cap-menu" ref={ref} style={{ left: pos.x, top: pos.y }}>
      <div className="cap-head">
        <b>{device.name}</b>
        <button type="button" className="cap-close" onClick={onClose}>
          ×
        </button>
      </div>

      {info === null && <p className="cap-empty">加载中…</p>}

      {info?.caps.length === 0 && (
        <p className="cap-empty">此设备暂无可配置项</p>
      )}

      {info?.caps.map((c) =>
        c.kind === "select" ? (
          <div className="cap-item" key={c.id}>
            <div className="cap-label">
              <b>{c.label}</b>
            </div>
            <div className="cap-opts">
              {c.options.map((o) => (
                <button
                  key={o.value}
                  type="button"
                  className={
                    (values[c.id] ?? c.default) === o.value ? "seg active" : "seg"
                  }
                  onClick={() => void commit(c.id, o.value)}
                >
                  {o.label}
                </button>
              ))}
            </div>
          </div>
        ) : (
          <div className="cap-item" key={c.id}>
            <div className="cap-label">
              <b>{c.label}</b>
              <em>
                {values[c.id] ?? c.default}
                {c.unit}
              </em>
            </div>
            <input
              type="range"
              min={c.min}
              max={c.max}
              step={c.step}
              value={values[c.id] ?? c.default}
              onChange={(e) =>
                setValues((v) => ({ ...v, [c.id]: +e.target.value }))
              }
              onMouseUp={(e) =>
                void commit(c.id, +(e.target as HTMLInputElement).value)
              }
              onTouchEnd={(e) =>
                void commit(c.id, +(e.target as HTMLInputElement).value)
              }
            />
          </div>
        )
      )}

      {note && <p className="cap-note">{note}</p>}
    </div>
  );
}
