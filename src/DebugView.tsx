import { useEffect, useMemo, useState } from "react";
import { api } from "./api";

interface Endpoint {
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

interface Exchange {
  request: number[];
  responses: number[][];
  error: string | null;
}

const hex = (bytes: number[]) =>
  bytes.map((b) => b.toString(16).padStart(2, "0")).join(" ");

const hex2 = (n: number) => `0x${n.toString(16).padStart(2, "0").toUpperCase()}`;

export default function DebugView() {
  const [endpoints, setEndpoints] = useState<Endpoint[]>([]);
  const [path, setPath] = useState("");
  const [frames, setFrames] = useState("");
  const [readLen, setReadLen] = useState(17);
  const [timeout, setTimeoutMs] = useState(300);
  const [gap, setGap] = useState(80);
  const [maxFrames, setMaxFrames] = useState(3);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<Exchange[] | null>(null);
  const [picked, setPicked] = useState<{ cmd: number; frame: number } | null>(null);
  const [offset, setOffset] = useState(7);

  const load = () => {
    api
      .hidEndpoints()
      .then((list: Endpoint[]) => {
        setEndpoints(list);
        if (!path && list.length) {
          const atk =
            list.find((e) => e.vid === 0x373b && e.outLen >= 17) ?? list[0];
          setPath(atk.path);
          setReadLen(atk.inLen || 17);
        }
      })
      .catch(() => {});
  };

  useEffect(load, []);

  const current = useMemo(
    () => endpoints.find((e) => e.path === path),
    [endpoints, path],
  );

  const groups = useMemo(() => {
    const map = new Map<string, Endpoint[]>();
    for (const e of endpoints) {
      const key = `${e.vid.toString(16).padStart(4, "0")}:${e.pid
        .toString(16)
        .padStart(4, "0")} ${e.name || "(未命名)"}`;
      const arr = map.get(key) ?? [];
      arr.push(e);
      map.set(key, arr);
    }
    return [...map.entries()];
  }, [endpoints]);

  const send = async () => {
    const list = frames
      .split("\n")
      .map((s) => s.trim())
      .filter(Boolean);
    if (!path || !list.length) return;
    setBusy(true);
    setPicked(null);
    try {
      const res = await api.hidExchange({
        path,
        frames: list,
        readLen,
        timeoutMs: timeout,
        gapMs: gap,
        maxFrames,
      });
      setResult(res);
    } catch {
      setResult(null);
    } finally {
      setBusy(false);
    }
  };

  const pickedFrame =
    result && picked ? result[picked.cmd]?.responses[picked.frame] : null;

  return (
    <div className="dbg">
      <section className="dbg-panel">
        <label className="dbg-field">
          <span>接口</span>
          <select
            value={path}
            onChange={(e: { target: { value: string } }) => {
              setPath(e.target.value);
              const ep = endpoints.find((x) => x.path === e.target.value);
              if (ep) setReadLen(ep.inLen || 17);
            }}
          >
            {groups.map(([label, list]) => (
              <optgroup key={label} label={label}>
                {list.map((ep) => (
                  <option key={ep.path} value={ep.path}>
                    {`in ${ep.inLen} / out ${ep.outLen} · ${hex2(
                      ep.usagePage,
                    )}/${hex2(ep.usage)}`}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </label>

        {current && (
          <div className="dbg-meta">
            <code>{current.path}</code>
            <div className="dbg-meta-row">
              <span>in {current.inLen}</span>
              <span>out {current.outLen}</span>
              <span>feature {current.featureLen}</span>
              <span>
                page {hex2(current.usagePage)} usage {hex2(current.usage)}
              </span>
            </div>
          </div>
        )}

        <label className="dbg-field">
          <span>报文（每行一条，十六进制）</span>
          <textarea
            value={frames}
            onChange={(e) => setFrames(e.target.value)}
            rows={6}
            spellCheck={false}
            placeholder={"08 7D 72 02 00 01 07 01\n08 7D 72 02 00 01 0F 01"}
          />
        </label>

        <div className="dbg-params">
          <label>
            读长度
            <input
              type="number"
              value={readLen}
              onChange={(e) => setReadLen(+e.target.value)}
            />
          </label>
          <label>
            超时 ms
            <input
              type="number"
              value={timeout}
              onChange={(e) => setTimeoutMs(+e.target.value)}
            />
          </label>
          <label>
            间隔 ms
            <input
              type="number"
              value={gap}
              onChange={(e) => setGap(+e.target.value)}
            />
          </label>
          <label>
            每次最多收
            <input
              type="number"
              value={maxFrames}
              onChange={(e) => setMaxFrames(+e.target.value)}
            />
          </label>
        </div>

        <div className="dbg-actions">
          <button type="button" className="btn primary" onClick={send} disabled={busy}>
            {busy ? "发送中…" : "发送"}
          </button>
          <button type="button" className="btn" onClick={load}>
            刷新设备
          </button>
        </div>

        <p className="dbg-warn">
          直接向设备写报文可能修改配置，请确认命令含义再发。
        </p>
      </section>

      <section className="dbg-panel dbg-result">
        <div className="dbg-head">
          <span>响应</span>
          {result && <span className="muted small">{result.length} 条命令</span>}
        </div>

        {!result && <p className="muted small">还没有发送过命令</p>}

        {result?.map((ex, ci) => (
          <div className="dbg-cmd" key={ci}>
            <div className="dbg-cmd-head">
              <span className="dbg-idx">#{ci + 1}</span>
              <code>{hex(ex.request)}</code>
            </div>
            {ex.error && <p className="dbg-error">{ex.error}</p>}
            {ex.responses.length === 0 && !ex.error && (
              <p className="muted small">无响应（超时）</p>
            )}
            {ex.responses.map((r, fi) => {
              const active = picked?.cmd === ci && picked?.frame === fi;
              return (
                <button
                  type="button"
                  key={fi}
                  className={`dbg-frame ${active ? "active" : ""}`}
                  onClick={() => setPicked({ cmd: ci, frame: fi })}
                >
                  <span className="dbg-frame-tag">响应 {fi + 1}</span>
                  <code>{hex(r)}</code>
                </button>
              );
            })}
          </div>
        ))}

        {pickedFrame && (
          <div className="dbg-bytes">
            <div className="dbg-head">
              <span>字节明细</span>
              <label className="dbg-offset">
                偏移
                <input
                  type="number"
                  min={0}
                  max={pickedFrame.length - 1}
                  value={offset}
                  onChange={(e) => setOffset(+e.target.value)}
                />
                <b>
                  {pickedFrame[offset] !== undefined
                    ? `${pickedFrame[offset]} (0x${pickedFrame[offset]
                        .toString(16)
                        .padStart(2, "0")})`
                    : "—"}
                </b>
              </label>
            </div>
            <div className="dbg-grid">
              {pickedFrame.map((b, i) => {
                // 1..100 的值很可能是电量，直接标出来
                const suspicious = b >= 1 && b <= 100;
                return (
                  <span
                    key={i}
                    className={`dbg-cell ${i === offset ? "cur" : ""} ${
                      suspicious ? "sus" : ""
                    }`}
                    onClick={() => setOffset(i)}
                  >
                    <em>{i}</em>
                    <b>{b.toString(16).padStart(2, "0")}</b>
                    <i>{b}</i>
                  </span>
                );
              })}
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
