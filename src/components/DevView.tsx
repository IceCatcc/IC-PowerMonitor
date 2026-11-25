import { useEffect, useState } from "react";
import { api } from "../api";
import { AdapterWizard } from "./AdapterWizard";
import DebugView from "../DebugView";
import type { AiSettings, Settings } from "../types";

interface Props {
  settings: Settings;
  onChange: (patch: Partial<Settings>) => void;
}

/**
 * 开发者页：AI 适配器生成 + 外部 agent Skill + HID 协议调试。
 * 面向想自己动手的用户，普通用户不需要进这里。
 */
export function DevView({ settings, onChange }: Props) {
  const ai = settings.ai;
  const [configOpen, setConfigOpen] = useState(false);
  const [skillOpen, setSkillOpen] = useState(false);
  const [skillDoc, setSkillDoc] = useState("");
  const [copied, setCopied] = useState(false);

  const configured = Boolean(ai?.apiKey?.trim());
  const patchAi = (patch: Partial<AiSettings>) =>
    onChange({ ai: { ...ai, ...patch } });

  // Esc 关闭配置弹层
  useEffect(() => {
    if (!configOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setConfigOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [configOpen]);

  const readSkill = async (): Promise<string> => {
    if (skillDoc) return skillDoc;
    const text = await api.aiSkillDoc();
    setSkillDoc(text);
    return text;
  };

  const toggleSkill = () => {
    if (skillOpen) {
      setSkillOpen(false);
      return;
    }
    setSkillOpen(true);
    if (!skillDoc) void readSkill().catch(() => setSkillDoc("读取失败"));
  };

  const copySkill = async () => {
    try {
      const text = await readSkill();
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      // 某些 webview 不给剪贴板权限：展开内容让用户手动全选
      setSkillOpen(true);
    }
  };

  const downloadSkill = async () => {
    try {
      const text = await readSkill();
      const url = URL.createObjectURL(
        new Blob([text], { type: "text/markdown;charset=utf-8" }),
      );
      const a = document.createElement("a");
      a.href = url;
      a.download = "SKILL.md";
      a.click();
      URL.revokeObjectURL(url);
    } catch {
      setSkillOpen(true);
    }
  };

  return (
    <div className="settings">
      {/* 配置入口：表单收在弹层里，不占页面 */}
      <section className="panel">
        <div className="panel-head">
          <h2>AI 接入</h2>
          <p>
            {configured
              ? `已配置 ${ai?.model || "模型"} · ${ai?.endpoint || "OpenAI 官方接口"}。Key 只保存在本机。`
              : "支持 OpenAI 兼容接口（DeepSeek / Kimi / 智谱 / OpenRouter 等），填好后即可自动生成适配器。"}
          </p>
        </div>
        <div className="seg-row">
          <button
            type="button"
            className="seg active"
            onClick={() => setConfigOpen(true)}
          >
            {configured ? "修改配置" : "配置 AI"}
          </button>
        </div>
      </section>

      <AdapterWizard aiConfigured={configured} />

      <section className="panel">
        <div className="panel-head">
          <h2>外部 Agent / Skill</h2>
          <p>
            不想填 API Key？把这份 Skill 交给 WorkBuddy / Claude Code / Cursor 等外部 agent，
            由它调用探测工具生成适配器。用户没装主程序也能走完整流程；已安装时脚本落盘
            10 秒内自动生效。
          </p>
        </div>
        <div className="seg-row">
          <button type="button" className="seg" onClick={toggleSkill}>
            {skillOpen ? "收起内容" : "查看 Skill 内容"}
          </button>
          <button type="button" className="seg" onClick={() => void copySkill()}>
            {copied ? "已复制" : "复制给 Agent"}
          </button>
          <button type="button" className="seg" onClick={() => void downloadSkill()}>
            下载 SKILL.md
          </button>
        </div>
        {skillOpen && (
          <pre className="script-preview skill-doc">{skillDoc || "正在读取…"}</pre>
        )}
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>HID 协议调试</h2>
          <p>手动向指定接口发报文、看原始应答 —— 摸清协议后再交给 AI 写成脚本。</p>
        </div>
      </section>
      <DebugView />

      {configOpen && (
        <div
          className="modal-backdrop"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setConfigOpen(false);
          }}
        >
          <div className="modal" role="dialog" aria-modal="true" aria-label="AI 接入配置">
            <div className="modal-head">
              <h2>AI 接入配置</h2>
              <button
                type="button"
                className="modal-close"
                aria-label="关闭"
                onClick={() => setConfigOpen(false)}
              >
                ×
              </button>
            </div>
            <p className="muted">
              修改后自动保存，关闭弹层即可。Key 只在本机配置文件里，不会上传。
            </p>

            <div className="field">
              <span className="field-label">API 地址（base URL，留空用官方 OpenAI）</span>
              <input
                className="text-input"
                type="text"
                placeholder="https://api.deepseek.com"
                value={ai?.endpoint ?? ""}
                onChange={(e) => patchAi({ endpoint: e.target.value })}
              />
            </div>

            <div className="field">
              <span className="field-label">API Key</span>
              <input
                className="text-input"
                type="password"
                placeholder="sk-..."
                value={ai?.apiKey ?? ""}
                onChange={(e) => patchAi({ apiKey: e.target.value })}
              />
            </div>

            <div className="field">
              <span className="field-label">模型名</span>
              <input
                className="text-input"
                type="text"
                placeholder="deepseek-chat / gpt-4o-mini / kimi-k2 ..."
                value={ai?.model ?? ""}
                onChange={(e) => patchAi({ model: e.target.value })}
              />
            </div>

            <div className="seg-row">
              <button
                type="button"
                className="seg active"
                onClick={() => setConfigOpen(false)}
              >
                完成
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
