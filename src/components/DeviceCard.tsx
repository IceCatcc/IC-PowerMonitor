import { BatteryRing } from "./BatteryRing";
import { PinIcon, BoltIcon, deviceIcon } from "./Icons";
import { transportLabel, type Device } from "../types";

interface Props {
  device: Device;
  pinned: boolean;
  onTogglePin: (id: string) => void;
}

const PROVIDER_LABEL: Record<string, string> = {
  "hid.generic": "HID",
  "ble.gatt": "BLE",
  none: "未知",
};

function timeAgo(ts?: number): string {
  if (!ts) return "—";
  const diff = Math.max(0, Date.now() - ts);
  if (diff < 5000) return "刚刚";
  if (diff < 60_000) return `${Math.floor(diff / 1000)} 秒前`;
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
  return `${Math.floor(diff / 3_600_000)} 小时前`;
}

export function DeviceCard({ device, pinned, onTogglePin }: Props) {
  const level = device.battery?.level ?? null;
  const charging = device.battery?.charging ?? false;
  const tone = level === null ? "unknown" : level >= 60 ? "good" : level >= 30 ? "warn" : "low";

  return (
    <article className={`card card-${tone}`} data-online={device.online}>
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
          <div>
            <dt>更新</dt>
            <dd>{timeAgo(device.battery?.updatedAt)}</dd>
          </div>
        </dl>
      </div>
    </article>
  );
}
