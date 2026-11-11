interface Props {
  level: number | null;
  charging?: boolean;
  size?: number;
  stroke?: number;
  label?: boolean;
}

const R = 42;
const CIRC = 2 * Math.PI * R;

export function BatteryRing({ level, charging = false, size = 104, stroke = 8, label = true }: Props) {
  const known = level !== null && level !== undefined;
  const pct = known ? Math.max(0, Math.min(100, level)) : 0;
  const tone = !known ? "unknown" : charging ? "charging" : pct >= 60 ? "good" : pct >= 30 ? "warn" : "low";
  const dash = (pct / 100) * CIRC;
  const dim = size < 64;

  return (
    <div className={`ring ring-${tone}`} style={{ width: size, height: size }}>
      <svg viewBox="0 0 100 100" width={size} height={size}>
        <circle
          className="ring-track"
          cx="50"
          cy="50"
          r={R}
          fill="none"
          strokeWidth={stroke}
        />
        {known && (
          <circle
            className="ring-value"
            cx="50"
            cy="50"
            r={R}
            fill="none"
            strokeWidth={stroke}
            strokeLinecap="round"
            strokeDasharray={`${dash} ${CIRC}`}
            transform="rotate(-90 50 50)"
          />
        )}
      </svg>
      {label && (
        <div className={`ring-label ${dim ? "dim" : ""}`}>
          {known ? (
            <>
              <b>{pct}</b>
              <span>%</span>
            </>
          ) : (
            <b className="na">--</b>
          )}
        </div>
      )}
      {charging && known && <div className="ring-bolt">⚡</div>}
    </div>
  );
}
