import { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import type { AiGenerateResult, AiProbeData } from "../types";

type Step = "collecting" | "select" | "generating" | "result";

interface Props {
  aiConfigured: boolean;
}

/**
 * AI 适配器向导：
 * 选目标设备 → 探测数据交给 AI 生成脚本 → 沙箱试运行 → 确认读数 → 落盘生效。
 * 设备已按物理设备合并，接口/通道由 AI 从探测数据里自行判断。
 */
export function AdapterWizard({ aiConfigured }: Props) {
  const [step, setStep] = useState<Step>("collecting");
  const [probe, setProbe] = useState<AiProbeData | null>(null);
  const [collectError, setCollectError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string>("");
  const [selectedKey, setSelectedKey] = useState<string>("");
  const [auto, setAuto] = useState(false);
  const [note, setNote] = useState("");
  const [feedback, setFeedback] = useState("");
  const [result, setResult] = useState<AiGenerateResult | null>(null);
  const [lastScript, setLastScript] = useState<string | null>(null);
  const [applied, setApplied] = useState<string | null>(null);
  const [applying, setApplying] = useState(false);

  const collect = useCallback(() => {
    setStep("collecting");
    setCollectError(null);
    api
      .aiCollect()
      .then((data) => {
        setProbe(data);
        setStep("select");
      })
      .catch((e) => {
        setCollectError(String(e));
        setStep("select");
      });
  }, []);

  useEffect(() => {
    collect();
  }, [collect]);

  const generate = async (feedbackText?: string) => {
    setStep("generating");
    setApplied(null);
    try {
      const r = await api.aiGenerate({
        target: auto ? "" : selected,
        note,
        feedback: feedbackText || undefined,
        previousScript: lastScript || undefined,
      });
      setResult(r);
      setLastScript(r.script);
      setFeedback("");
      setStep("result");
    } catch (e) {
      setResult({
        script: "",
        id: "",
        name: "",
        priority: 0,
        source: "",
        readings: [],
        attempts: 0,
        error: String(e),
      });
      setStep("result");
    }
  };

  const apply = async () => {
    if (!result) return;
    setApplying(true);
    try {
      const r = await api.aiApply(result.script);
      setApplied(
        r.replaced
          ? `已覆盖更新「${r.id}」并重新加载数据源`
          : `适配器「${r.id}」已生效，主界面应该很快能看到读数`,
      );
    } catch (e) {
      setApplied(`应用失败：${e}`);
    } finally {
      setApplying(false);
    }
  };

  if (step === "collecting") {
    return (
      <section className="panel">
        <div className="panel-head">
          <h2>AI 适配器</h2>
        </div>
        <p className="muted">正在扫描本机设备……</p>
      </section>
    );
  }

  if (collectError) {
    return (
      <section className="panel">
        <div className="panel-head">
          <h2>AI 适配器</h2>
        </div>
        <p className="muted">探测失败：{collectError}</p>
        <button type="button" className="seg" onClick={collect}>
          重试
        </button>
      </section>
    );
  }

  // ---------- 步骤 1：选目标设备 ----------
  if (step === "select") {
    const hid = probe?.hid ?? [];
    const ble = probe?.ble ?? [];
    const loaded = probe?.adapters ?? [];

    return (
      <section className="panel">
        <div className="panel-head">
          <h2>AI 适配器</h2>
          <p>
            选择要适配的设备即可，接口和数据通道由 AI 自行判断。生成后会自动试运行。
            已有适配器：{loaded.length > 0 ? loaded.join("、") : "无"}。
          </p>
        </div>

        <div className="device-picker">
          <ul>
            <li className={auto ? "on" : ""}>
              <label>
                <input
                  type="radio"
                  name="ai-target"
                  checked={auto}
                  onChange={() => setAuto(true)}
                />
                <span className="picker-name">让 AI 自动判断目标设备</span>
              </label>
            </li>
            {hid.map((d) => {
              const key = `hid:${d.vid}:${d.pid}`;
              const on = !auto && selectedKey === key;
              // 接口细节只在 hover 提示里给出，别让用户去想"该选哪个通道"
              const channels = d.channels
                .map((c) => `${c.usagePage} · ${c.inLen}/${c.outLen}B · ${c.transport}`)
                .join("\n");
              return (
                <li key={key} className={on ? "on" : ""} title={channels}>
                  <label>
                    <input
                      type="radio"
                      name="ai-target"
                      checked={on}
                      onChange={() => {
                        setSelected(d.name);
                        setSelectedKey(key);
                        setAuto(false);
                      }}
                    />
                    <span className="picker-name">
                      {d.name} <span className="picker-level">{d.vid}/{d.pid}</span>
                    </span>
                  </label>
                </li>
              );
            })}
            {ble.map((d) => {
              const key = `ble:${d.id}`;
              const on = !auto && selectedKey === key;
              return (
                <li key={key} className={on ? "on" : ""}>
                  <label>
                    <input
                      type="radio"
                      name="ai-target"
                      checked={on}
                      onChange={() => {
                        setSelected(d.name);
                        setSelectedKey(key);
                        setAuto(false);
                      }}
                    />
                    <span className="picker-name">
                      {d.name} <span className="picker-level">BLE · {d.services.length} 个服务</span>
                    </span>
                  </label>
                </li>
              );
            })}
          </ul>
          {hid.length === 0 && ble.length === 0 && (
            <p className="muted">没有探测到任何设备。确认设备已连接后点「重新扫描」。</p>
          )}
        </div>

        <div className="field">
          <span className="field-label">补充说明（可选）</span>
          <input
            className="text-input"
            type="text"
            placeholder="型号、已知协议资料、想读到的信息……"
            value={note}
            onChange={(e) => setNote(e.target.value)}
          />
        </div>

        {!aiConfigured && (
          <p className="hint-line">尚未配置 AI 接口，请先点上方「配置 AI」填写 API 信息。</p>
        )}

        <div className="seg-row">
          <button
            type="button"
            className="seg active"
            disabled={!aiConfigured || (!auto && !selected) || hid.length + ble.length === 0}
            onClick={() => void generate()}
          >
            开始生成
          </button>
          <button type="button" className="seg" onClick={collect}>
            重新扫描
          </button>
        </div>
        <p className="hint-line">
          生成过程约 1~3 分钟：AI 会根据探测数据写脚本，程序自动试运行并把错误回传修正。
        </p>
      </section>
    );
  }

  // ---------- 步骤 2：生成中 ----------
  if (step === "generating") {
    return (
      <section className="panel">
        <div className="panel-head">
          <h2>AI 适配器</h2>
        </div>
        <p className="muted">正在与 AI 协作生成并试运行脚本，可能需要 1~3 分钟，请勿关闭窗口……</p>
      </section>
    );
  }

  // ---------- 步骤 3：结果 ----------
  const hasReading = result?.readings.some((r) => r.level !== null) ?? false;
  const ok = result != null && result.error === null && hasReading;

  return (
    <section className="panel">
      <div className="panel-head">
        <h2>AI 适配器</h2>
        {result && (
          <p>
            {ok ? (
              <>
                生成成功（尝试 {result.attempts} 轮），适配器 <b>{result.name || result.id}</b>：
              </>
            ) : (
              <>
                尝试 {result.attempts} 轮后未完成。{result.error}
              </>
            )}
          </p>
        )}
      </div>

      {result && result.readings.length > 0 && (
        <div className="device-picker">
          <ul>
            {result.readings.map((r, i) => (
              <li key={i}>
                <span className="picker-name">
                  {r.device}（{r.transport}）
                </span>
                <span className="picker-level">
                  电量 {r.level !== null ? `${r.level}%` : "--"}
                  {r.charging !== null ? (r.charging ? " · 充电中" : " · 未充电") : ""}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}

      {ok && (
        <p className="hint-line">
          请对照设备真实电量确认上面的数字是否正确（厂商软件 / 设备指示灯 / Windows
          蓝牙设置都可以）。不对就填反馈让 AI 修正。
        </p>
      )}

      {result && result.script && (
        <details>
          <summary className="muted">查看脚本源码</summary>
          <pre className="script-preview">{result.script}</pre>
        </details>
      )}

      {applied && <p className="hint-line">{applied}</p>}

      <div className="field">
        <span className="field-label">反馈（读数不对 / 想调整时填写）</span>
        <input
          className="text-input"
          type="text"
          placeholder="例：真实电量是 68%，脚本读到 255；充电状态没变化……"
          value={feedback}
          onChange={(e) => setFeedback(e.target.value)}
        />
      </div>

      <div className="seg-row">
        {ok && (
          <button type="button" className="seg active" disabled={applying} onClick={() => void apply()}>
            {applying ? "应用中…" : "应用适配器"}
          </button>
        )}
        <button
          type="button"
          className="seg"
          disabled={applying || (result != null && result.script === "")}
          onClick={() => void generate(feedback || "用户未填写反馈")}
        >
          重新生成
        </button>
        <button
          type="button"
          className="seg"
          onClick={() => {
            setResult(null);
            setLastScript(null);
            setApplied(null);
            collect();
          }}
        >
          返回
        </button>
      </div>
    </section>
  );
}
