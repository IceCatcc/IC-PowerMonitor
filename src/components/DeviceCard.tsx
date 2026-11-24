import { BatteryRing } from "./BatteryRing";
import { PinIcon, BoltIcon, deviceIcon } from "./Icons";
import { transportLabel, type Device } from "../types";

interface Props {
  device: Device;
  pinned: boolean;
  onTogglePin: (id: string) => void;
  onConfigure?: (device: Device, x: number, y: number) => void;
}

const PROVIDER_LABEL: Record<string, string> = {
  "hid.generic": "HID",
  "ble.gatt": "BLE",
  none: "未知",
};


export function DeviceCard({ device, pinned, onTogglePin, onConfigure }: Props) {
  const level = device.battery?.level ?? null;
  const charging = device.battery?.charging ?? false;
  const tone = level === null ? "unknown" : level >= 30 ? "good" : level >= 10 ? "warn" : "low";

  return (
    <article
      className={`card card-${tone}`}
      data-online={device.online}
      onContextMenu={(e) => {
        e.preventDefault();
        onConfigure?.(device, e.clientX, e.clientY);
      }}
    >
      <header className="card-head">
        <div className="card-icon">
          {deviceIcon(device.kind, 20)}
          {charging && <BoltIcon size={10} className="card-bolt" />}
        </div>
        <div className="card-title">
          <h3 title={device.name}>{device.name}</h3>
          <div className="card-tags">
            <span className="tag">{transportLabel(device.transport)}</span>
            {device.vendor && <span className="tag ghost">{device.vendor}</span>}
          </div>
        </div>
        <button
          type="button"
          className={`pin-btn ${pinned ? "on" : ""}`}
          onClick={() => onTogglePin(device.id)}
          title={pinned ? "从任务栏移除" : "显示在任务栏"}
          aria-pressed={pinned}
        >
          <PinIcon size={15} />
        </button>
      </header>

      <div className="card-body">
        <BatteryRing level={level} charging={charging} size={96} />
        <dl className="card-meta">
          <div>
            <dt>数据源</dt>
            <dd>{PROVIDER_LABEL[device.provider] ?? device.provider}</dd>
          </div>
          <div>
            <dt>连接</dt>
            <dd>{transportLabel(device.transport)}</dd>
          </div>
        </dl>
      </div>
    </article>
  );
}
