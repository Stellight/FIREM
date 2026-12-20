import React, { useState } from "react";
import {
  AlertTriangle,
  History,
  Plus,
  ShieldCheck,
  Trash2,
  Undo2,
} from "lucide-react";
import type { Environment } from "./Dependencies";

type Change = { name: string; version: string | null };
type Diff = {
  name: string;
  action: string;
  from: string | null;
  to: string | null;
  declared: string | null;
  locked: string | null;
  via: string[] | null;
};
export type Plan = {
  planId: string;
  directory: string;
  scope: string;
  target: string;
  offline: boolean;
  baseline: string;
  tool: string | null;
  diff: Diff[];
  warnings: string[];
  blockers: string[];
  created: number;
  status: string;
  result: {
    step?: string;
    reconciliation?: string;
    error?: string;
    backup?: string;
    existed?: boolean;
    unchanged?: boolean;
    rolledBack?: boolean;
    remaining?: unknown[];
    replaced?: string;
  };
};
const actions: Record<string, string> = {
  install: "安装",
  remove: "卸载",
  upgrade: "升级",
  downgrade: "降级",
};
const stages: Record<string, string> = {
  pending: "待审批",
  rejected: "已拒绝",
  applied: "已验证",
  restored: "已恢复",
  failed: "执行失败",
  interrupted: "执行中断",
  preparing: "准备中",
  switching: "切换中",
  restoring: "恢复中",
  stale: "已过期",
};
const reasons: Record<string, string> = {
  runtime: "运行时不符",
  conflict: "引入约束冲突",
  lockConflict: "锁定与声明冲突",
  missing: "本地缺失",
  mismatch: "声明不符",
  lockMismatch: "锁定不符",
  unknown: "未验证",
};

export function Changes({
  environment,
  history,
  busy,
  send,
}: {
  environment: Environment;
  history: Plan[];
  busy: boolean;
  send: (action: string, params: object, done: () => void) => void;
}) {
  const [draft, setDraft] = useState<Change[]>([{ name: "", version: "" }]);
  const [online, setOnline] = useState(false);
  const [active, setActive] = useState("");
  const [restore, setRestore] = useState("");
  const [editing, setEditing] = useState(false);
  const r = environment.runtime;
  const plans = history.filter(
    (p) => p.directory === environment.directory && p.scope === r.scope,
  );
  const diagnostics = r.diagnostics ?? [];
  function change(index: number, fields: Partial<Change>) {
    setDraft(
      draft.map((row, i) => (i === index ? { ...row, ...fields } : row)),
    );
  }
  const readonly =
    (r.kind === "Python" && ![".venv", "venv"].includes(r.scope)) ||
    r.notes.some((n) => n.includes("pnpm") || n.includes("允许使用系统包"));
  const [more, setMore] = useState(false);
  return (
    <div className="change-panel">
      <div className="title">
        <h4>依赖诊断 · {diagnostics.length}</h4>
        {!readonly && (
          <button disabled={busy} onClick={() => setEditing(!editing)}>
            <Plus />
            {editing ? "收起编辑" : "新建变更"}
          </button>
        )}
      </div>
      {readonly && (
        <p className="warning">
          此环境仅支持诊断。变更需本地独立虚拟环境或独立 npm 目录。
        </p>
      )}
      {!diagnostics.length && (
        <p>未发现可确认的冲突。未验证项、共享关系和全局安装仍需单独核对。</p>
      )}
      {diagnostics.slice(0, more ? undefined : 4).map((d, i) => (
        <p className="warning" key={i}>
          {reasons[d.code]} · {d.parent && d.parent + " → "}
          {d.name} 要求 {d.spec || "已安装"}，
          {d.code === "lockConflict" ? "锁定" : "当前"} {d.actual || "未发现"}
        </p>
      ))}
      {diagnostics.length > 4 && (
        <button onClick={() => setMore(!more)}>
          {more ? "收起" : "查看全部诊断"}
        </button>
      )}
      {editing && !readonly && (
        <form
          className="editor"
          onSubmit={(event) => {
            event.preventDefault();
            send(
              "preview",
              {
                directory: environment.directory,
                scope: r.scope,
                changes: draft,
                offline: !online,
              },
              () => {
                setEditing(false);
                setActive("");
                setOnline(false);
                setDraft([{ name: "", version: "" }]);
              },
            );
          }}
        >
          <p>
            只修改本地安装目录，清单和锁文件保持原样。填写精确版本，或选择卸载。
          </p>
          {draft.map((row, i) => (
            <div className="edit-row" key={i}>
              <input
                required
                disabled={busy}
                placeholder="包名"
                aria-label="包名"
                value={row.name}
                onChange={(e) => change(i, { name: e.target.value.trim() })}
              />
              <select
                disabled={busy}
                aria-label="变更操作"
                value={row.version === null ? "remove" : "set"}
                onChange={(e) =>
                  change(i, {
                    version: e.target.value === "remove" ? null : "",
                  })
                }
              >
                <option value="set">指定版本</option>
                <option value="remove">卸载</option>
              </select>
              {row.version !== null ? (
                <input
                  required
                  aria-label="精确版本"
                  placeholder="例如 1.2.3"
                  disabled={busy}
                  value={row.version}
                  onChange={(e) =>
                    change(i, { version: e.target.value.trim() })
                  }
                />
              ) : (
                <span />
              )}
              <button
                aria-label="移除此行"
                type="button"
                disabled={busy || draft.length === 1}
                onClick={() => setDraft(draft.filter((_, j) => j !== i))}
              >
                <Trash2 />
              </button>
            </div>
          ))}
          <label>
            <input
              disabled={busy}
              type="checkbox"
              checked={online}
              onChange={(e) => setOnline(e.target.checked)}
            />
            审批后允许访问公共包源
          </label>
          {!online && (
            <p>
              默认离线 ·{" "}
              {r.kind === "Python"
                ? "使用数据目录的 wheels 文件夹"
                : "使用 FIREM 的 npm-cache 缓存"}
            </p>
          )}
          <div className="actions">
            <button
              type="button"
              disabled={busy || draft.length >= 20}
              onClick={() => setDraft([...draft, { name: "", version: "" }])}
            >
              添加一项
            </button>
            <button disabled={busy} className="primary">
              预览变更
            </button>
          </div>
        </form>
      )}
      {plans.length > 0 && (
        <h4>
          <History />
          变更与恢复点
        </h4>
      )}
      {plans.map((plan, i) => {
        const token = plan.planId,
          result = plan.result;
        const show = active ? active === token : i === 0;
        return (
          <div key={token} className="change-entry">
            <button
              className="plan-title"
              aria-expanded={show}
              onClick={() => {
                setActive(show ? "none" : token);
                setRestore("");
              }}
            >
              <span>{stages[plan.status]}</span>
              {plan.diff.map((d) => d.name).join("、")}
              <small>
                {new Date(plan.created * 1000).toLocaleString("zh-CN")}
              </small>
            </button>
            {show && (
              <div className="plan-details">
                <p>目标　{plan.target}</p>
                <p>
                  计划 {token} · 基线 {plan.baseline.slice(0, 12)}
                </p>
                {plan.diff.map((d) => (
                  <div className="change-item" key={d.name}>
                    <b>
                      {actions[d.action]} {d.name}　{d.from ?? "未安装"} →{" "}
                      {d.to ?? "移除"}
                    </b>
                    <p>
                      声明 {d.declared || "—"}　锁定 {d.locked || "—"}　引入方{" "}
                      {d.via?.join("、") || "未发现"}
                    </p>
                  </div>
                ))}
                {plan.status === "pending" && (
                  <>
                    {plan.tool && (
                      <p>
                        工具　{plan.tool} · {plan.offline ? "离线" : "允许联网"}
                      </p>
                    )}
                    {plan.warnings.map((w) => (
                      <p className="warning" key={w}>
                        {w}
                      </p>
                    ))}
                    <p>
                      审批后准备安装副本，保留原安装目录作为恢复点。需额外磁盘空间，后续外部改动会阻止恢复。
                    </p>
                    {plan.blockers.map((b) => (
                      <p className="blocker" key={b}>
                        <AlertTriangle />
                        {b}
                      </p>
                    ))}
                    <div className="actions">
                      <button
                        disabled={busy}
                        onClick={() =>
                          send(
                            "decide",
                            { planId: token, approve: false },
                            () => {},
                          )
                        }
                      >
                        拒绝计划
                      </button>
                      <button
                        disabled={busy || !!plan.blockers.length}
                        className="primary"
                        onClick={() =>
                          send(
                            "decide",
                            { planId: token, approve: true },
                            () => {},
                          )
                        }
                      >
                        <ShieldCheck />
                        批准并执行
                      </button>
                    </div>
                  </>
                )}
                {result.step && <p>{result.step}</p>}
                {result.error && (
                  <p className="blocker">
                    {result.error} ·{" "}
                    {result.unchanged ? "原安装保持不变" : "请核对目录状态"}
                  </p>
                )}
                {plan.status === "interrupted" && (
                  <p className="blocker">
                    任务已中断，未重放。
                    {result.reconciliation || "请核对安装目录及恢复点。"}
                  </p>
                )}
                {result.backup &&
                  result.existed &&
                  ["applied", "interrupted", "failed"].includes(
                    plan.status,
                  ) && <p>恢复目录　{result.backup}</p>}
                {result.replaced && <p>恢复前副本　{result.replaced}</p>}
                {plan.status === "applied" && (
                  <>
                    <p>执行后诊断项 {result.remaining?.length ?? 0} 条</p>
                    {restore !== token ? (
                      <button disabled={busy} onClick={() => setRestore(token)}>
                        <Undo2 />
                        恢复到变更前
                      </button>
                    ) : (
                      <>
                        <p className="warning">
                          恢复整个安装目录，当前版本另存为副本。若文件已变化，操作将被阻止。
                        </p>
                        <div className="actions">
                          <button
                            disabled={busy}
                            onClick={() => setRestore("")}
                          >
                            取消
                          </button>
                          <button
                            className="primary"
                            disabled={busy}
                            onClick={() =>
                              send(
                                "restore",
                                { planId: token, approve: true },
                                () => setRestore(""),
                              )
                            }
                          >
                            确认恢复
                          </button>
                        </div>
                      </>
                    )}
                  </>
                )}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
