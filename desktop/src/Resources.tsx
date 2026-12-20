import React, { useState, useEffect } from "react";
import { RefreshCw, ShieldCheck, Moon, Sun, Trash2 } from "lucide-react";
import { call } from "./rpc";

type Location = { directory: string; scope: string };
type Item = Location & {
  kind: "env" | "cache" | "other";
  allowed: boolean;
  snapshot: string | null;
  size: { bytes: number; unique: number; linked: number; skipped: number };
};
type Project = { id: string; path: string; sleeping: boolean; items: Item[] };
type Operation = "clean" | "sleep" | "wake";
type Plan = {
  project: string;
  planId: string;
  operation: Operation;
  items: (Location & { bytes: number; configChanged: boolean })[];
};
const verbs = { clean: "清理", sleep: "休眠", wake: "唤醒" };
const route = (i: Location) => [i.directory, i.scope].filter(Boolean).join("/");
const total = (items: Item[], field: keyof Item["size"] = "unique") =>
  items.reduce((sum, i) => sum + i.size[field], 0);
function bytes(n: number) {
  let unit = 0;
  while (n >= 1024 && unit < 4) {
    n /= 1024;
    unit++;
  }
  return (
    n.toLocaleString("zh-CN", { maximumFractionDigits: 1 }) +
    " " +
    ["B", "KB", "MB", "GB", "TB"][unit]
  );
}

export function Resources({
  reload,
  run,
  busy,
  label,
  query,
}: {
  reload: () => Promise<void>;
  run: (task: string, work: () => Promise<void>) => Promise<void>;
  busy: boolean;
  label: (dir: string) => string;
  query: string;
}) {
  const [projects, setProjects] = useState<Project[]>([]);
  const [selected, setSelected] = useState(new Set<Item>());
  const [plan, setPlan] = useState<Plan>();
  const [message, setMessage] = useState("");
  async function load() {
    const result = await call<{ projects: Project[] }>("resources", {
      action: "list",
    });
    setSelected(new Set());
    setProjects(
      result.projects.sort((a, b) => total(b.items) - total(a.items)),
    );
  }
  function refresh() {
    setMessage("");
    void run("盘点项目空间", load);
  }
  useEffect(refresh, []);
  function preview(p: Project, operation: Operation) {
    setMessage("");
    void run("核对文件与共享引用", async () => {
      setPlan(
        await call<Plan>("resources", {
          action: "preview",
          id: p.id,
          operation,
          items: p.items
            .filter((i) => selected.has(i))
            .map(({ directory, scope }) => ({ directory, scope })),
        }),
      );
    });
  }
  function decide(current: Plan, approve: boolean) {
    void run("处理资源计划", async () => {
      try {
        await call("resources", {
          action: "decide",
          planId: current.planId,
          approve,
        });
        setMessage(
          approve
            ? {
                clean: "已清理选中的缓存",
                sleep: "项目已休眠，快照已保护",
                wake: "项目已唤醒，文件校验通过",
              }[current.operation]
            : "已取消，文件未改动",
        );
      } finally {
        setPlan(undefined);
        if (approve) {
          await load();
          await reload();
        }
      }
    });
  }
  const all = projects.flatMap((p) => p.items);
  const matching = projects.filter((p) =>
    [label(p.path), ...p.items.map(route)].some((t) =>
      t.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  );
  if (plan)
    return (
      <div className="resources">
        <h2>
          {verbs[plan.operation]}预览 · {label(plan.project)}
        </h2>
        <div className="resourceCard">
          <strong>
            <ShieldCheck /> {plan.items.length} 项 ·{" "}
            {bytes(plan.items.reduce((n, i) => n + i.bytes, 0))}
          </strong>
          <p>
            {
              {
                clean:
                  "将永久删除下列缓存。下次运行可能需要重新生成或联网下载，离线安装可能受影响。",
                sleep:
                  "将先保存并校验压缩快照，再移除下列环境目录。保留源码和配置。快照会占用额外空间，实际净释放量可能较小。",
                wake: "将从本地快照恢复环境并核验文件。已有的不同内容会阻止恢复。",
              }[plan.operation]
            }
          </p>
          {plan.items.map((i) => (
            <div className="spaceRow" key={route(i)}>
              <span>
                {route(i)} {i.configChanged && " · 项目配置已变化，请复核依赖"}
              </span>
              <b>{bytes(i.bytes)}</b>
            </div>
          ))}
          <p>请先关闭使用这些目录的程序。审批有效期为 15 分钟。</p>
          <div className="spaceActions">
            <button disabled={busy} onClick={() => decide(plan, false)}>
              取消计划
            </button>
            <button
              className="primary"
              disabled={busy}
              onClick={() => decide(plan, true)}
            >
              确认{verbs[plan.operation]}
            </button>
          </div>
        </div>
      </div>
    );
  return (
    <div className="resources">
      <div className="spaceActions">
        <h2>资源中心</h2>
        <button disabled={busy} onClick={refresh}>
          <RefreshCw />
          重新盘点
        </button>
      </div>
      {message && <div className="message">{message}</div>}
      <div className="spaceStats">
        {[
          ["去重后占用", total(all)],
          ["已安装环境", total(all.filter((i) => i.kind === "env"))],
          [
            "可清理缓存",
            total(
              all.filter((i) => i.kind === "cache" && i.allowed),
              "bytes",
            ),
          ],
        ].map(([title, n]) => (
          <div key={title}>
            {title}
            <strong>{bytes(Number(n))}</strong>
          </div>
        ))}
      </div>
      <p>
        总计按文件长度估算并去除重复硬链接，明细显示原始大小。Webpack
        缓存已计入安装环境。共享资源、未知文件及 Docker 数据卷受保护。
        {total(all, "skipped") > 0 &&
          "部分路径不可读或为链接，统计可能不完整。"}
      </p>
      {!busy && !matching.length && (
        <div className="empty">{query ? "没有匹配的资源" : "请先导入项目"}</div>
      )}
      {matching.map((p) => {
        const env = p.items.filter(
          (i) => i.kind === "env" && (!p.sleeping || i.snapshot),
        );
        const count = p.items.filter((i) => selected.has(i)).length;
        return (
          <div className="resourceCard" key={p.id}>
            <div className="spaceActions">
              <strong>
                {label(p.path)} {p.sleeping && " · 休眠中"}
              </strong>
              <b>{bytes(total(p.items))}</b>
            </div>
            <div className="spaceBar">
              {p.items.map((i) => (
                <div
                  key={route(i)}
                  className={i.kind}
                  title={route(i) + " · " + bytes(i.size.unique)}
                  style={{ flexGrow: i.size.unique }}
                />
              ))}
            </div>
            {p.items.map((i) => (
              <div className="spaceRow" key={route(i)}>
                <label>
                  {i.kind === "cache" && (
                    <input
                      type="checkbox"
                      disabled={!i.allowed || busy}
                      checked={selected.has(i)}
                      onChange={(e) => {
                        const next = new Set(selected);
                        if (e.target.checked) next.add(i);
                        else next.delete(i);
                        setSelected(next);
                      }}
                    />
                  )}
                  <i className={i.kind} />
                  {i.kind === "other"
                    ? "源码及其他"
                    : i.kind === "cache"
                      ? "缓存"
                      : "环境"}{" "}
                  · {route(i)}
                </label>
                <small>
                  {i.snapshot
                    ? "受保护快照"
                    : i.size.skipped
                      ? "链接或不可读"
                      : i.size.linked
                        ? "含硬链接"
                        : !i.allowed
                          ? "保留"
                          : i.kind === "cache"
                            ? "可清理"
                            : "可休眠"}
                </small>
                <b>{bytes(i.size.bytes)}</b>
              </div>
            ))}
            <div className="spaceActions">
              {p.items.some((i) => i.kind === "cache") && (
                <button
                  disabled={busy || !count}
                  onClick={() => preview(p, "clean")}
                >
                  <Trash2 />
                  预览清理 ({count})
                </button>
              )}
              {env.length > 0 && (
                <button
                  disabled={busy || env.some((i) => !i.allowed)}
                  onClick={() => preview(p, p.sleeping ? "wake" : "sleep")}
                >
                  {p.sleeping ? <Sun /> : <Moon />}
                  {p.sleeping ? "唤醒项目" : "休眠项目"}
                </button>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
