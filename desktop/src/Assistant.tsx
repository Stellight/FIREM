import React, { useState, useEffect } from "react";
import { Sparkles, ShieldCheck, Settings2 } from "lucide-react";
import { call } from "./rpc";
import type { Environment } from "./Dependencies";
const models = {
  ollama: ["Ollama · 本机", "http://127.0.0.1:11434/api/chat", "qwen2.5:7b"],
  deepseek: [
    "DeepSeek API",
    "https://api.deepseek.com/chat/completions",
    "deepseek-chat",
  ],
  compatible: [
    "OpenAI 兼容接口",
    "https://api.openai.com/v1/chat/completions",
    "",
  ],
  codex: ["Codex · Responses API", "https://api.openai.com/v1/responses", ""],
};
type Config = {
  provider: keyof typeof models;
  endpoint: string;
  model: string;
  verified: boolean;
  modelLevel: number;
  projectLevel: number;
  maxTokens: number;
  dailyLimit: number;
};
type Info = {
  config: Config;
  revision: string;
  hasKey: boolean;
  level: number;
  used: number;
  history: {
    created: number;
    model: string;
    endpoint: string;
    level: number;
    source: boolean;
    status: string;
    tokens?: number;
  }[];
};
type Plan = {
  planId: string;
  endpoint: string;
  model: string;
  level: number;
  context: object;
  body: object;
  maxTokens: number;
  source: boolean;
};
type Result = {
  summary: string;
  tokens?: number;
  fixes: { name: string; version: string }[];
  issues: {
    name: string;
    parent?: string;
    code: string;
    constraint?: string;
    installed?: string;
    locked?: string;
  }[];
};
const stages: Record<string, string> = {
  pending: "待审批",
  rejected: "已拒绝",
  expired: "已过期",
  sending: "发送中或已中断",
  done: "已完成",
  failed: "请求失败",
};
const reason: Record<string, string> = {
  conflict: "引入冲突",
  lockConflict: "声明与锁定冲突",
  lockMismatch: "锁定不符",
  missing: "缺失",
  mismatch: "版本不符",
  runtime: "运行时不符",
  unknown: "待核对",
};
const levels = [
  "L0 · 禁用",
  "L1 · 元数据",
  "L2 · 最多 40 行源码",
  "L3 · 最多 120 行源码",
];
export function Assistant({
  id,
  envs,
  busy,
  run,
  repair,
}: {
  id: string;
  envs: Environment[];
  busy: boolean;
  run: (work: () => Promise<void>) => Promise<void>;
  repair: (args: object) => void;
}) {
  const [info, setInfo] = useState<Info>();
  const [draft, setDraft] = useState<Config>();
  const [key, setKey] = useState("");
  const [clear, setClear] = useState(false);
  const [editing, setEditing] = useState(false);
  const [index, setIndex] = useState(0);
  const [source, setSource] = useState(false);
  const [path, setPath] = useState("");
  const [start, setStart] = useState(1);
  const [end, setEnd] = useState(1);
  const [plan, setPlan] = useState<Plan>();
  const [approve, setApprove] = useState(false);
  const [result, setResult] = useState<Result>();
  const [origin, setOrigin] = useState("");
  const [notice, setNotice] = useState("");
  const api = <T,>(action: string, params: object = {}) =>
    call<T>("ai", { id, action, ...params });
  async function refresh() {
    const data = await api<Info>("get");
    setInfo(data);
    setDraft(data.config);
  }
  useEffect(() => {
    void run(refresh);
  }, [id]);
  if (!info || !draft)
    return (
      <button disabled={busy} onClick={() => void run(refresh)}>
        读取模型配置
      </button>
    );
  const env = envs[index];
  const target = { directory: env?.directory, scope: env?.runtime.scope };
  const selection = { ...target, source: source ? { path, start, end } : null };
  function update(p: Partial<Config>) {
    setDraft({ ...draft!, ...p });
  }
  function reset() {
    setKey("");
    setClear(false);
    setEditing(false);
    setSource(false);
    setPath("");
    setDraft(info!.config);
  }
  function save() {
    void run(async () => {
      const saved = await api<Info>("save", {
        config: draft,
        revision: info!.revision,
        key: clear ? "" : key || undefined,
      });
      reset();
      setResult(undefined);
      setDraft(saved.config);
      setInfo(saved);
      setNotice("已保存项目模型配置");
    });
  }
  function diagnose(local: boolean) {
    setResult(undefined);
    setNotice("");
    setApprove(false);
    void run(async () => {
      if (local) {
        setOrigin("本地规则");
        setResult(await api<Result>("local", { selection: target }));
      } else setPlan(await api<Plan>("preview", { selection }));
    });
  }
  function decide(p: Plan, send: boolean) {
    void run(async () => {
      try {
        const data = await api<Result>("decide", {
          planId: p.planId,
          approve: send,
          approveSource: approve,
          selection,
        });
        if (send) {
          setOrigin(p.model);
          setResult(data);
        } else setNotice("已拒绝，未发送数据");
      } finally {
        setPlan(undefined);
        setApprove(false);
        await refresh();
      }
    });
  }
  const sameEndpoint =
    draft.endpoint === info.config.endpoint &&
    draft.provider === info.config.provider;
  if (plan)
    return (
      <div className="ai">
        <h4>
          <ShieldCheck />
          发送前审批 · L{plan.level}
        </h4>
        <p>
          {plan.model}　→　{plan.endpoint}
        </p>
        <p>
          仅此一次，10 分钟内有效。最多生成 {plan.maxTokens} 个
          token，服务方可能计费。不会自动切换接收方。
        </p>
        {plan.source && (
          <p className="warning">
            包含源码 · {target.directory}/{path} · 第 {start}–{end} 行
          </p>
        )}
        <pre>{JSON.stringify(plan.context, null, 2)}</pre>
        <details>
          <summary>查看完整请求体</summary>
          <pre>{JSON.stringify(plan.body, null, 2)}</pre>
        </details>
        {plan.source && (
          <label>
            <input
              type="checkbox"
              checked={approve}
              onChange={(e) => setApprove(e.target.checked)}
            />
            已核对片段及接收方，允许此次源码外发
          </label>
        )}
        <div className="actions">
          <button disabled={busy} onClick={() => decide(plan, false)}>
            拒绝发送
          </button>
          <button
            className="primary"
            disabled={busy || (plan.source && !approve)}
            onClick={() => decide(plan, true)}
          >
            批准并发送
          </button>
        </div>
      </div>
    );
  return (
    <div className="ai">
      <div className="title">
        <h4>
          <Sparkles />
          AI 辅助
        </h4>
        <button
          disabled={busy}
          onClick={() => {
            setNotice("");
            if (editing) reset();
            else setEditing(true);
          }}
        >
          <Settings2 />
          {editing ? "取消配置" : "模型配置"}
        </button>
      </div>
      {notice && <div className="message">{notice}</div>}
      {editing ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <fieldset disabled={busy}>
            <div className="aiGrid">
              <label>
                服务
                <select
                  value={draft.provider}
                  onChange={(e) => {
                    const provider = e.target.value as Config["provider"];
                    update({
                      provider,
                      endpoint: models[provider][1],
                      model: models[provider][2],
                      verified: false,
                      modelLevel: 1,
                    });
                    setKey("");
                    setClear(false);
                  }}
                >
                  {Object.entries(models).map(([k, v]) => (
                    <option key={k} value={k}>
                      {v[0]}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                模型 ID
                <input
                  required
                  value={draft.model}
                  placeholder="填写服务提供的模型名"
                  onChange={(e) => update({ model: e.target.value })}
                />
              </label>
            </div>
            <label className="wide">
              完整接收地址
              <input
                required
                readOnly={["deepseek", "codex"].includes(draft.provider)}
                value={draft.endpoint}
                onChange={(e) => {
                  update({ endpoint: e.target.value, verified: false });
                  setKey("");
                }}
              />
            </label>
            <label className="wide">
              API 密钥
              <input
                type="password"
                autoComplete="new-password"
                disabled={clear}
                value={key}
                onChange={(e) => setKey(e.target.value)}
                placeholder={
                  sameEndpoint && info.hasKey
                    ? "已加密保存，留空保留"
                    : "可选，本机 Ollama 可留空"
                }
              />
            </label>
            {sameEndpoint && info.hasKey && (
              <label>
                <input
                  type="checkbox"
                  checked={clear}
                  onChange={(e) => setClear(e.target.checked)}
                />
                清除已存密钥
              </label>
            )}
            <div className="aiGrid">
              {(["projectLevel", "modelLevel"] as const).map((k) => (
                <label key={k}>
                  {k === "projectLevel" ? "项目权限上限" : "模型权限上限"}
                  <select
                    value={draft[k]}
                    onChange={(e) => update({ [k]: Number(e.target.value) })}
                  >
                    {levels.map((l, i) => (
                      <option value={i} key={l}>
                        {l}
                      </option>
                    ))}
                  </select>
                </label>
              ))}
              <label>
                24 小时请求上限
                <input
                  type="number"
                  required
                  min={1}
                  max={1000}
                  value={draft.dailyLimit}
                  onChange={(e) =>
                    update({ dailyLimit: Number(e.target.value) })
                  }
                />
              </label>
              <label>
                单次输出 token 上限
                <input
                  type="number"
                  required
                  min={256}
                  max={4096}
                  value={draft.maxTokens}
                  onChange={(e) =>
                    update({ maxTokens: Number(e.target.value) })
                  }
                />
              </label>
            </div>
            <label>
              <input
                type="checkbox"
                checked={draft.verified}
                onChange={(e) => update({ verified: e.target.checked })}
              />
              我已核实该接收方及地址
            </label>
            <p>
              取项目与模型权限的较低值。未核实的端点最多 L1，仅核实的 DeepSeek
              官方端点可用 L3。切换地址会清除原密钥。Codex 通过云端 API 调用。
            </p>
            <button className="primary">保存模型配置</button>
          </fieldset>
        </form>
      ) : (
        <>
          <div className="component">
            <strong>
              {info.level ? info.config.model : "模型调用已关闭"} · L
              {info.level}
            </strong>
            <p>
              {info.config.endpoint} · 过去 24 小时 {info.used}/
              {info.config.dailyLimit} 次
            </p>
            {env ? (
              <>
                <label className="wide">
                  诊断环境
                  <select
                    value={index}
                    disabled={busy}
                    onChange={(e) => {
                      setIndex(Number(e.target.value));
                      setSource(false);
                      setPath("");
                      setResult(undefined);
                    }}
                  >
                    {envs.map((e, i) => (
                      <option key={i} value={i}>
                        {e.directory} · {e.runtime.kind} · {e.runtime.scope}
                      </option>
                    ))}
                  </select>
                </label>
                <p>
                  模型只接收预览中的诊断证据，可选附加源码。规则诊断在本机完成。
                </p>
                {info.level >= 2 && (
                  <label>
                    <input
                      type="checkbox"
                      checked={source}
                      disabled={busy}
                      onChange={(e) => setSource(e.target.checked)}
                    />
                    附加选定源码片段
                  </label>
                )}
                {source && (
                  <>
                    <label className="wide">
                      相对当前组件的路径
                      <input
                        disabled={busy}
                        value={path}
                        placeholder="例如 src/main.py"
                        onChange={(e) => setPath(e.target.value)}
                      />
                    </label>
                    <div className="aiGrid">
                      <label>
                        起始行
                        <input
                          type="number"
                          min={1}
                          disabled={busy}
                          value={start}
                          onChange={(e) => setStart(Number(e.target.value))}
                        />
                      </label>
                      <label>
                        结束行
                        <input
                          type="number"
                          min={start}
                          disabled={busy}
                          value={end}
                          onChange={(e) => setEnd(Number(e.target.value))}
                        />
                      </label>
                    </div>
                    <p>请自行检查敏感信息。自动检测无法识别所有凭据。</p>
                  </>
                )}
                <div className="actions">
                  <button disabled={busy} onClick={() => diagnose(true)}>
                    本地规则诊断
                  </button>
                  <button
                    className="primary"
                    disabled={busy || !info.level || (source && !path)}
                    onClick={() => diagnose(false)}
                  >
                    预览模型请求
                  </button>
                </div>
                {result && (
                  <div className="environment">
                    <strong>
                      {origin} · 诊断建议{" "}
                      {result.tokens != null &&
                        " · " + result.tokens + " tokens"}
                    </strong>
                    <p style={{ whiteSpace: "pre-wrap" }}>{result.summary}</p>
                    {result.issues.map((d, i) => (
                      <p key={i}>
                        {reason[d.code] ?? d.code}　
                        {d.parent && d.parent + " → "}
                        {d.name}　{d.installed || "—"}　
                        {d.constraint || d.locked}
                      </p>
                    ))}
                    {result.fixes.map((f) => (
                      <div className="title" key={f.name}>
                        <code>
                          {f.name} → {f.version}
                        </code>
                        <button
                          disabled={busy}
                          onClick={() =>
                            repair({ ...target, changes: [f], offline: true })
                          }
                        >
                          预览修复
                        </button>
                      </div>
                    ))}
                    <p>
                      建议仅供参考。修复会创建离线变更预览，执行需另行批准。
                    </p>
                  </div>
                )}
              </>
            ) : (
              <p>当前项目没有可诊断的 Python 或 Node.js 环境。</p>
            )}
          </div>
          <details>
            <summary>外发审批记录 · 最近 20 条</summary>
            {!info.history.length && <p>尚无记录</p>}
            {info.history.map((x, i) => (
              <div className="component" key={i}>
                <b>
                  {stages[x.status]} · {x.model} · L{x.level} ·{" "}
                  {x.source ? "含源码" : "元数据"}
                </b>
                <p>
                  {x.endpoint} · {new Date(x.created * 1000).toLocaleString()} ·{" "}
                  {x.tokens ?? "—"} tokens
                </p>
              </div>
            ))}
          </details>
        </>
      )}
    </div>
  );
}
