import React, { useState, useEffect } from "react";
import { Plug, RefreshCw, ShieldCheck, KeyRound } from "lucide-react";
import { call } from "./rpc";

type Client = {
  id: string;
  label: string;
  projects: string[];
  dependencies: boolean;
  state: string;
  expires: number;
};
type Event = {
  clientId: string | null;
  operation: string;
  project: string | null;
  outcome: string;
  created: number;
};
type Access = {
  clients: Client[];
  history: Event[];
  token: string | null;
  command: string;
  args: string[];
};
const status: Record<string, string> = {
  active: "有效",
  revoked: "已撤销",
  expired: "已过期",
  empty: "无关联项目",
  allowed: "允许",
  denied: "拒绝",
  invalid: "参数无效",
  failed: "失败",
};
const titles: Record<string, string> = {
  initialize: "连接",
  ping: "连接检查",
  "tools/list": "工具清单",
  grant_metadata: "授权摘要",
  grant_diagnostics: "授权摘要与依赖",
  revoke: "撤销授权",
  unknown_method: "未开放的方法",
  unknown_tool: "未开放的工具",
  invalid: "无效请求",
  firem_list_projects: "项目列表",
  firem_get_project: "项目详情",
  firem_list_environments: "环境摘要",
  firem_list_dependencies: "依赖明细",
  firem_diagnose_dependencies: "依赖诊断",
};
const date = (v: number) => new Date(v * 1000).toLocaleString("zh-CN");
export function Mcp({
  projects,
  busy,
  run,
}: {
  projects: { id: string; name: string }[];
  busy: boolean;
  run: (task: string, work: () => Promise<void>) => Promise<void>;
}) {
  const [access, setAccess] = useState<Access>();
  const [label, setLabel] = useState("");
  const [days, setDays] = useState(30);
  const [deps, setDeps] = useState(false);
  const [ids, setIds] = useState<string[]>([]);
  const [confirm, setConfirm] = useState("");
  const [review, setReview] = useState(false);
  const [filter, setFilter] = useState("");
  const [vscode, setVscode] = useState(true);
  function update(action: string, params: object = {}) {
    void run("读取 MCP 权限", async () => {
      const data = await call<Access>("mcp", { action, ...params });
      setAccess(data);
      setConfirm("");
      setReview(false);
      if (action === "issue") {
        setLabel("");
        setDeps(false);
        setIds([]);
        setFilter("");
      }
    });
  }
  useEffect(() => update("list"), []);
  const project = (id: string) => projects.find((p) => p.id === id)?.name ?? id;
  const client = (id: string | null) =>
    access?.clients.find((c) => c.id === id)?.label ?? "未知凭据";
  const server = {
    command: access?.command,
    args: access?.args,
    env: {
      FIREM_MCP_TOKEN: vscode
        ? "${input:firemToken}"
        : "<请在客户端安全注入授权令牌>",
    },
  };
  const config = vscode
    ? {
        inputs: [
          {
            id: "firemToken",
            type: "promptString",
            description: "FIREM 只读授权令牌",
            password: true,
          },
        ],
        servers: { firem: { type: "stdio", ...server } },
      }
    : { mcpServers: { firem: server } };
  return (
    <div className="resources mcp">
      <div className="spaceActions">
        <h2>MCP 接入</h2>
        <button
          disabled={busy || !!access?.token}
          onClick={() => update("list")}
        >
          <RefreshCw />
          刷新授权与审计
        </button>
      </div>
      <p>
        外部工具通过标准输入输出读取已授权项目的缓存。请在项目详情中重新检查以更新索引。外部工具可能将结果传给模型，请核实接收方。
      </p>
      {access && (
        <>
          <div className="resourceCard">
            {access.token ? (
              <>
                <strong>
                  <KeyRound />
                  授权令牌仅显示一次
                </strong>
                <p>
                  将令牌交给对应客户端。离开此页后无法再次查看。请勿将令牌提交到仓库。
                </p>
                <input
                  aria-label="一次性显示的令牌"
                  readOnly
                  value={access.token}
                  onFocus={(e) => e.currentTarget.select()}
                />
                <button
                  disabled={busy}
                  onClick={() => setAccess({ ...access, token: null })}
                >
                  已保存，隐藏令牌
                </button>
              </>
            ) : review ? (
              <>
                <strong>
                  <ShieldCheck />
                  确认授权给 {label}
                </strong>
                <p>
                  {ids.map(project).join("、")} · {days} 天
                </p>
                <p>
                  {deps
                    ? "允许读取项目、环境、依赖包名、版本、冲突和本地修复建议。"
                    : "仅允许读取项目及组件名称、技术栈、环境版本与包数量。"}
                </p>
                <div className="spaceActions">
                  <button disabled={busy} onClick={() => setReview(false)}>
                    返回修改
                  </button>
                  <button
                    className="primary"
                    disabled={busy}
                    onClick={() =>
                      update("issue", {
                        label,
                        projects: ids,
                        days,
                        dependencies: deps,
                        confirm: true,
                      })
                    }
                  >
                    确认签发
                  </button>
                </div>
              </>
            ) : (
              <>
                <strong>
                  <Plug />
                  新建只读授权
                </strong>
                <div className="mcpFields">
                  <input
                    aria-label="客户端名称"
                    disabled={busy}
                    maxLength={60}
                    placeholder="客户端名称，例如 VS Code"
                    value={label}
                    onChange={(e) => setLabel(e.target.value)}
                  />
                  <select
                    aria-label="有效期"
                    value={days}
                    disabled={busy}
                    onChange={(e) => setDays(Number(e.target.value))}
                  >
                    {[1, 7, 30, 90].map((n) => (
                      <option key={n} value={n}>
                        有效期 {n} 天
                      </option>
                    ))}
                  </select>
                </div>
                {projects.length ? (
                  <div className="mcpProjects">
                    {projects.map((p) => (
                      <label title={p.id} key={p.id}>
                        <input
                          type="checkbox"
                          checked={ids.includes(p.id)}
                          disabled={
                            busy || (ids.length >= 100 && !ids.includes(p.id))
                          }
                          onChange={(e) =>
                            setIds(
                              e.target.checked
                                ? [...ids, p.id]
                                : ids.filter((i) => i !== p.id),
                            )
                          }
                        />
                        {p.name}
                      </label>
                    ))}
                  </div>
                ) : (
                  <p>请先导入项目。</p>
                )}
                <label>
                  <input
                    type="checkbox"
                    checked={deps}
                    disabled={busy}
                    onChange={(e) => setDeps(e.target.checked)}
                  />
                  同时开放依赖明细与诊断
                </label>
                <div className="spaceActions">
                  <button
                    className="primary"
                    disabled={busy || !ids.length || !label.trim()}
                    onClick={() => setReview(true)}
                  >
                    核对授权 ({ids.length})
                  </button>
                </div>
              </>
            )}
          </div>
          <details className="resourceCard" open={!!access.token || undefined}>
            <summary>客户端配置 · VS Code 与通用 MCP</summary>
            <div className="snapshot-tabs">
              <button aria-pressed={vscode} onClick={() => setVscode(true)}>
                VS Code
              </button>
              <button aria-pressed={!vscode} onClick={() => setVscode(false)}>
                通用配置
              </button>
            </div>
            <p>
              {vscode
                ? "合并到 VS Code 用户级 mcp.json，启动 firem 时按提示输入令牌。"
                : "将示例合并到客户端配置，使用客户端的密钥管理功能向 FIREM_MCP_TOKEN 注入令牌。"}
            </p>
            <pre tabIndex={0}>{JSON.stringify(config, null, 2)}</pre>
          </details>
          <h3>已签发授权</h3>
          {!access.clients.length && <p>尚未开放任何项目。</p>}
          {access.clients.map((c) => (
            <div className="resourceCard" key={c.id}>
              <div className="spaceActions">
                <strong>
                  {c.label} · {status[c.state]}
                </strong>
                <small>{c.id.slice(0, 8)}</small>
              </div>
              <p>
                {c.projects.map(project).join("、") || "项目已移除"} ·{" "}
                {c.dependencies ? "包含依赖诊断" : "项目与环境摘要"} ·{" "}
                {date(c.expires)} 到期
              </p>
              {c.state === "active" && (
                <div className="spaceActions">
                  {confirm === c.id ? (
                    <>
                      <button onClick={() => setConfirm("")}>取消</button>
                      <button
                        disabled={busy || !!access.token}
                        onClick={() =>
                          update("revoke", { clientId: c.id, confirm: true })
                        }
                      >
                        确认撤销
                      </button>
                    </>
                  ) : (
                    <button
                      disabled={busy || !!access.token}
                      onClick={() => setConfirm(c.id)}
                    >
                      撤销授权
                    </button>
                  )}
                </div>
              )}
            </div>
          ))}
          <div className="spaceActions">
            <h3>权限审计 · 最近 100 条</h3>
            <select
              aria-label="筛选审计"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            >
              <option value="">全部事件</option>
              <option value="denied">仅拒绝</option>
              <option value="allowed">仅允许</option>
            </select>
          </div>
          {access.history
            .filter((e) => !filter || e.outcome === filter)
            .map((e, i) => (
              <div className="spaceRow" key={i}>
                <span>
                  {client(e.clientId)} {e.clientId?.slice(0, 8)} ·{" "}
                  {titles[e.operation] ?? e.operation}
                  {e.project && " · " + project(e.project)}
                </span>
                <small>{date(e.created)}</small>
                <b className={e.outcome}>{status[e.outcome]}</b>
              </div>
            ))}
        </>
      )}
    </div>
  );
}
