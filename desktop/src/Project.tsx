import { Assistant } from "./Assistant";
import { Snapshots, type Catalog } from "./Snapshots";
import { Changes, type Plan } from "./Changes";
import { Dependencies, type Environment } from "./Dependencies";
import React, { useEffect, useState } from "react";
import {
  Star,
  X,
  FileCode2,
  Trash2,
  ExternalLink,
  RefreshCw,
  Tags,
  LoaderCircle,
} from "lucide-react";
import { call } from "./rpc";
import type { Saved } from "./main";

type Observation = {
  kind: string;
  files: string[];
  findings: string[];
  found: string[];
  missing: string[];
};
type Inspection = {
  checkedAt: number;
  snapshotWarnings?: string[];
  environments: Environment[];
  cached: boolean;
  components: {
    directory: string;
    available: boolean;
    observations: Observation[];
  }[];
};
export function Project({
  items,
  label,
  close,
  reload,
}: {
  items: Saved[];
  label: (path: string) => string;
  close: () => void;
  reload: (removed: boolean) => Promise<void>;
}) {
  const { id, project, tags, favorite } = items[0];
  const [draft, setDraft] = useState(tags.join("，"));
  const [report, setReport] = useState<Inspection>();
  const [confirm, setConfirm] = useState(false);
  const [snapshots, setSnapshots] = useState<Catalog>();
  const [tab, setTab] = useState<"runtime" | "snapshots" | "ai">("runtime");
  async function loadSnapshots() {
    setSnapshots(await call<Catalog>("snapshot", { id, action: "list" }));
  }
  function snapshot(params: object, success?: (value: unknown) => void) {
    void run(async () => {
      const result = await call<{
        status?: string;
        verified?: boolean;
        previous?: string;
      }>("snapshot", { id, ...params });
      success?.(result);
      if (result.verified) {
        setReport(await call<Inspection>("inspect", { id }));
        setMessage(
          "环境已恢复，目录内容已核对" +
            (result.previous ? "。原目录副本 " + result.previous : ""),
        );
        await history();
      }
      await loadSnapshots();
    });
  }
  const [plans, setPlans] = useState<Plan[]>([]);
  async function history() {
    setPlans((await call<{ items: Plan[] }>("history", { id })).items);
  }
  function send(action: string, params: object, done: () => void) {
    void run(async () => {
      try {
        const result = await call<{
          status?: string;
          result?: { error?: string };
        }>(action, { id, ...params });
        done();
        if (result.result?.error) setError(result.result.error);
        if (action !== "preview" && result.status !== "rejected")
          setReport(await call<Inspection>("inspect", { id }));
      } finally {
        await history();
      }
    });
  }
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  async function run(work: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setMessage("");
    setError("");
    try {
      await work();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  function inspect() {
    void run(async () => {
      await history();
      if (!report) {
        const cache = await call<Omit<Inspection, "components">>(
          "dependencies",
          { id },
        );
        if (cache.environments.length) setReport({ ...cache, components: [] });
      }
      setReport(await call<Inspection>("inspect", { id }));
    });
  }
  useEffect(inspect, [id]);
  function update(fields: { tags?: string[]; favorite?: boolean }) {
    void run(async () => {
      await call("update", { id, ...fields });
      await reload(false);
      if (fields.tags) setDraft([...new Set(fields.tags)].join("，"));
      setMessage(
        fields.tags ? "标签已保存" : fields.favorite ? "已收藏" : "已取消收藏",
      );
    });
  }
  function open(directory?: string) {
    void run(async () => {
      await call("open", { id, directory });
      setMessage("已请求 VS Code 打开 " + label(directory ?? project));
    });
  }
  return (
    <div
      className="overlay"
      onClick={() => {
        if (!busy) close();
      }}
    >
      <div
        role="dialog"
        aria-label="项目详情"
        onClick={(e) => e.stopPropagation()}
      >
        <button
          disabled={busy}
          className="close"
          aria-label="关闭详情"
          onClick={close}
        >
          <X />
        </button>
        <small>项目详情</small>
        <h2>{label(project)}</h2>
        <code>{id}</code>
        <div className="actions">
          <button className="primary" disabled={busy} onClick={() => open()}>
            <ExternalLink />用 VS Code 打开
          </button>
          <button
            disabled={busy}
            aria-pressed={favorite}
            onClick={() => update({ favorite: !favorite })}
          >
            <Star fill={favorite ? "currentColor" : "none"} />
            {favorite ? "已收藏" : "收藏"}
          </button>
        </div>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            update({
              tags: draft
                .split(/[,，]/)
                .map((s) => s.trim())
                .filter(Boolean),
            });
          }}
        >
          <label htmlFor="tags">
            <Tags />
            项目标签
          </label>
          <div className="actions">
            <input
              id="tags"
              value={draft}
              disabled={busy}
              placeholder="用逗号分隔，例如 个人，工具"
              onChange={(e) => setDraft(e.target.value)}
            />
            <button disabled={busy}>保存标签</button>
          </div>
        </form>
        {busy && (
          <p role="status">
            <LoaderCircle className="spin" /> 正在处理…
          </p>
        )}
        {error && (
          <div className="message error" role="alert">
            {error}
          </div>
        )}
        {message && (
          <div className="message" role="status">
            {message}
          </div>
        )}
        {report?.snapshotWarnings?.map((w) => (
          <p key={w} className="warning">
            自动快照 · {w}
          </p>
        ))}
        <div className="snapshot-tabs">
          <button
            aria-pressed={tab === "runtime"}
            disabled={busy}
            onClick={() => setTab("runtime")}
          >
            运行时与依赖
          </button>
          <button
            aria-pressed={tab === "snapshots"}
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await loadSnapshots();
                setTab("snapshots");
              })
            }
          >
            快照与方案
          </button>
          <button
            aria-pressed={tab === "ai"}
            disabled={busy}
            onClick={() => setTab("ai")}
          >
            AI 辅助
          </button>
        </div>
        {tab === "ai" ? (
          <Assistant
            id={id}
            envs={report?.environments ?? []}
            busy={busy}
            run={run}
            repair={(params) =>
              send("preview", params, () => {
                setTab("runtime");
                setMessage(
                  "已生成离线修复预览，请在对应环境的变更与恢复点中核对。",
                );
              })
            }
          />
        ) : tab === "snapshots" && snapshots ? (
          <Snapshots
            environments={report?.environments ?? []}
            catalog={snapshots}
            busy={busy}
            send={snapshot}
          />
        ) : (
          <>
            <div className="title">
              <h4>环境检查</h4>
              <button disabled={busy} onClick={inspect}>
                <RefreshCw />
                重新检查
              </button>
            </div>
            <p>
              静态检查 ·
              从本地元数据读取版本，检查不运行项目脚本，变更需逐项预览并审批。
            </p>
            {report && (
              <p>
                {report.cached ? "上次索引" : "检查于"}{" "}
                {new Date(report.checkedAt * 1000).toLocaleString("zh-CN")}
              </p>
            )}
            {items.map((c) => {
              const data = report?.components.find(
                (item) => item.directory === c.directory,
              );
              return (
                <div className="component" key={c.directory}>
                  <h4>
                    <FileCode2 />
                    {label(c.directory)}
                    {project !== c.directory && (
                      <button
                        className="open-component"
                        disabled={busy}
                        onClick={() => open(c.directory)}
                      >
                        <ExternalLink />
                        打开组件
                      </button>
                    )}
                  </h4>
                  {Object.entries(c.evidence).map(([kind, files]) => (
                    <p key={kind}>
                      {kind}　{files.join("、")}
                    </p>
                  ))}
                  <p>
                    缓存检查时间　
                    {new Date(c.checkedAt * 1000).toLocaleString("zh-CN")}
                  </p>
                  {data && !data.available && (
                    <p className="warning">
                      目录不可用或已重定向，请重新扫描。
                    </p>
                  )}
                  {report?.environments
                    .filter((e) => e.directory === c.directory)
                    .map((e) => (
                      <Dependencies
                        key={e.runtime.kind + e.runtime.scope}
                        environment={e}
                      >
                        <Changes
                          environment={e}
                          history={plans}
                          send={send}
                          busy={busy || !!report.cached}
                        />
                      </Dependencies>
                    ))}
                  {data?.observations.map((o) => (
                    <div className="observation" key={o.kind}>
                      <b>{o.kind}</b>
                      {o.findings.map((s) => (
                        <p key={s}>{s}</p>
                      ))}
                      {o.files.length > 0 && (
                        <p>本地线索　{o.files.join("、")}</p>
                      )}
                      {o.found.length > 0 && (
                        <p>PATH 中发现　{o.found.join("、")}</p>
                      )}
                      {o.missing.length > 0 && (
                        <p className="warning">
                          PATH 中未发现　{o.missing.join("、")}
                        </p>
                      )}
                    </div>
                  ))}
                </div>
              );
            })}
          </>
        )}
        <div className="component">
          {confirm ? (
            <>
              <p>
                确认从项目库移除「{label(project)}」及其 {items.length}{" "}
                个组件？收藏与标签将清除，源码和环境保留。移除后此项目的快照和方案将无法通过项目库访问。
              </p>
              <div className="actions">
                <button disabled={busy} onClick={() => setConfirm(false)}>
                  取消
                </button>
                <button
                  disabled={busy}
                  className="danger"
                  onClick={() =>
                    void run(async () => {
                      await call("remove", { id, confirm: true });
                      await reload(true);
                    })
                  }
                >
                  确认移除
                </button>
              </div>
            </>
          ) : (
            <button
              className="danger"
              disabled={busy}
              onClick={() => setConfirm(true)}
            >
              <Trash2 />
              从项目库移除
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
