import React, { useState } from "react";
import { ChevronDown, ChevronRight, Box, Search } from "lucide-react";

const labels = {
  mismatch: "约束不符",
  lockMismatch: "锁定不符",
  missing: "本地缺失",
  unknown: "未验证",
  match: "符合",
  installed: "仅已安装",
};
type Status = keyof typeof labels;
type Dependency = {
  declared: string | null;
  locked: string | null;
  installed: string | null;
  status: Status;
  sources: string[];
  via: string[];
};
export type Environment = {
  directory: string;
  runtime: {
    kind: string;
    scope: string;
    version: string | null;
    requirement: string | null;
    compatible: boolean | null;
    executable: string | null;
    diagnostics?: {
      code: string;
      name: string;
      parent?: string;
      spec?: string;
      actual?: string;
    }[];
    notes: string[];
    complete: boolean;
  };
  packages: Record<string, Dependency>;
};
const different = (p: Dependency) =>
  ["mismatch", "lockMismatch", "missing"].includes(p.status);
const priority = (p: Dependency) =>
  different(p) ? 0 : p.status === "unknown" ? 1 : p.declared ? 2 : 3;

const displayName = (key: string) => key.split("/node_modules/").at(-1) ?? key;

// Walk reverse edges only for the expanded row. Stop at a direct declaration.
function introduction(packages: Record<string, Dependency>, name: string) {
  const queue = [name];
  const next = new Map<string, string>();
  const seen = new Set(queue);
  for (const current of queue) {
    const p = packages[current];
    if (p.declared) {
      const path = [current];
      let child = next.get(current);
      while (child) {
        path.push(child);
        child = next.get(child);
      }
      return path.length > 1 ? path.map(displayName).join(" → ") : null;
    }
    for (const parent of p.via) {
      if (!seen.has(parent) && Object.hasOwn(packages, parent)) {
        seen.add(parent);
        queue.push(parent);
        next.set(parent, current);
      }
    }
  }
  return null;
}

export function Dependencies({
  environment,
  children,
}: {
  environment: Environment;
  children?: React.ReactNode;
}) {
  const { runtime: r, packages } = environment;
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState("all");
  const [expanded, setExpanded] = useState<string>();
  const [limit, setLimit] = useState(40);
  const all = Object.entries(packages);
  const visible = all
    .filter(
      ([key, p]) =>
        key.toLowerCase().includes(query.toLowerCase().trim()) &&
        (mode === "all" ||
          (mode === "diff" && different(p)) ||
          (mode === "unknown" && p.status === "unknown") ||
          (mode === "direct" && p.declared) ||
          (mode === "installed" && p.installed)),
    )
    .sort(
      (a, b) => priority(a[1]) - priority(b[1]) || a[0].localeCompare(b[0]),
    );
  const chain =
    expanded && Object.hasOwn(packages, expanded)
      ? introduction(packages, expanded)
      : null;
  const python = r.kind === "Python";
  return (
    <div className="environment">
      <div className="runtime">
        <Box />
        <strong>
          {python ? "Python" : "Node.js"} {r.version || "版本未知"}
        </strong>
        <code>{r.scope}</code>
        {r.requirement && (
          <span
            className="state"
            data-status={
              r.compatible === null
                ? "unknown"
                : r.compatible
                  ? "match"
                  : "mismatch"
            }
          >
            {r.requirement} ·{" "}
            {r.compatible === null
              ? "未验证"
              : r.compatible
                ? "符合"
                : "约束不符"}
          </span>
        )}
      </div>
      {r.version && (
        <p>
          {python
            ? "版本来源 · pyvenv.cfg"
            : "版本来源 · PATH 首个 Node.js 的文件版本"}
        </p>
      )}
      {r.executable && <p>{r.executable}</p>}
      {r.notes.map((note) => (
        <p key={note} className="warning">
          {note}
        </p>
      ))}
      {children}
      <div className="counts">
        <span>已安装 {all.filter(([, p]) => p.installed).length}</span>
        <span>差异 {all.filter(([, p]) => different(p)).length}</span>
        <span>
          未验证 {all.filter(([, p]) => p.status === "unknown").length}
        </span>
      </div>
      {!!all.length && (
        <>
          <div className="dep-controls">
            <label className="search">
              <Search />
              <input
                aria-label="搜索依赖"
                value={query}
                placeholder="搜索依赖"
                onChange={(e) => {
                  setQuery(e.target.value);
                  setLimit(40);
                }}
              />
            </label>
            <select
              aria-label="筛选依赖"
              value={mode}
              onChange={(e) => {
                setMode(e.target.value);
                setLimit(40);
              }}
            >
              <option value="all">全部依赖</option>
              <option value="diff">仅看差异</option>
              <option value="unknown">未验证</option>
              <option value="direct">直接声明</option>
              <option value="installed">已安装</option>
            </select>
          </div>
          <div className="dep-grid headings">
            <span>依赖包</span>
            <span>声明</span>
            <span>锁定</span>
            <span>已安装</span>
            <span>比较</span>
          </div>
          {visible.slice(0, limit).map(([key, p]) => (
            <React.Fragment key={key}>
              <button
                className="dep-grid"
                aria-expanded={expanded === key}
                onClick={() => setExpanded(expanded === key ? undefined : key)}
              >
                <span>
                  {expanded === key ? <ChevronDown /> : <ChevronRight />}
                  {displayName(key)}
                </span>
                <span>{p.declared || "—"}</span>
                <span>{p.locked || "—"}</span>
                <span>{p.installed || "—"}</span>
                <span className="state" data-status={p.status}>
                  {labels[p.status]}
                </span>
              </button>
              {expanded === key && (
                <div className="proof">
                  <p>
                    {p.declared
                      ? "直接声明"
                      : p.via.length
                        ? "间接引入"
                        : "未发现直接声明"}
                    {p.via.length > 0 && " · 引入方 " + p.via.join("、")}
                  </p>
                  {chain && <p>引入路径　{chain}</p>}
                  {p.sources.map((s) => (
                    <p key={s}>{s}</p>
                  ))}
                  {p.status === "unknown" && (
                    <p>安装证据不完整，或版本、条件和来源无法可靠比较。</p>
                  )}
                </div>
              )}
            </React.Fragment>
          ))}
          {!visible.length && <p>没有匹配的依赖</p>}
          {visible.length > limit && (
            <button onClick={() => setLimit(limit + 40)}>
              显示更多（剩余 {visible.length - limit}）
            </button>
          )}
        </>
      )}
    </div>
  );
}
