import React, { useState } from "react";
import {
  Camera,
  Copy,
  ArrowRight,
  History,
  Layers,
  GitCompareArrows,
  RotateCcw,
  Trash2,
  Pencil,
  ShieldCheck,
} from "lucide-react";
import type { Environment } from "./Dependencies";

type Scope = { directory: string; scope: string };
type Summary = {
  fileCount: number;
  bytes: number;
  packageCount: number;
  present: boolean;
  runtime: { version?: string } | null;
};
type Snapshot = Scope & {
  id: string;
  name: string;
  kind: string;
  created: number;
  summary: Summary;
};
type Profile = Scope & {
  id: string;
  name: string;
  active: number;
  head: string;
};
export type Catalog = {
  snapshots: Snapshot[];
  profiles: Profile[];
  automatic: Scope[];
  pending: (Scope & { planId: string; created: number })[];
  events: (Scope & { created: number; status: string; planId: string })[];
};
type Delta = { name: string; from: string | null; to: string | null };
type Diff = {
  from: Summary;
  to: Summary;
  packages: Delta[];
  config: Delta[];
  files: Delta[];
};
type Preview = {
  planId: string;
  target: string;
  diff: Diff;
  snapshotId: string;
  profileId?: string;
};
type Send = (params: object, success?: (result: unknown) => void) => void;
const time = (s: number) =>
  new Date(s * 1000).toLocaleString("zh-CN", { hour12: false });
const kind: Record<string, string> = {
  manual: "手动",
  sleep: "休眠",
  auto: "自动",
  protected: "恢复前保护",
};
const describe = (s: Snapshot) =>
  s.name + " · " + time(s.created) + " · " + s.id.slice(0, 6);
const describeRuntime = (s: Summary) =>
  !s.present
    ? "目录不存在"
    : (s.runtime?.version ?? "版本未知") +
      " · " +
      s.packageCount +
      " 个包 · " +
      s.fileCount +
      " 个文件";
const keyOf = (item: Scope) => JSON.stringify([item.directory, item.scope]);

function Details({ diff }: { diff: Diff }) {
  const [limit, setLimit] = useState(30);
  return (
    <div className="diff">
      <p>
        {describeRuntime(diff.from)}　→　{describeRuntime(diff.to)}
      </p>
      <div className="counts">
        <span>新增 {diff.packages.filter((p) => p.from === null).length}</span>
        <span>移除 {diff.packages.filter((p) => p.to === null).length}</span>
        <span>
          版本变化{" "}
          {diff.packages.filter((p) => p.from !== null && p.to !== null).length}
        </span>
        <span>文件及目录差异 {diff.files.length}</span>
      </div>
      {diff.packages.map((p) => (
        <div className="delta" key={p.name}>
          <b>{p.name}</b>
          <span>{p.from ?? "未安装"}</span>
          <ArrowRight />
          <span>{p.to ?? "移除"}</span>
        </div>
      ))}
      {diff.config.length > 0 && (
        <p className="warning">
          配置指纹不同，恢复时保留当前文件　
          {diff.config.map((c) => c.name).join("、")}
        </p>
      )}
      {diff.files.length > 0 && (
        <details>
          <summary>查看文件差异</summary>
          {diff.files.slice(0, limit).map((f) => (
            <p key={f.name}>
              {f.from === null ? "新增" : f.to === null ? "移除" : "修改"}　
              {f.name}
            </p>
          ))}
          {limit < diff.files.length && (
            <button onClick={() => setLimit(limit + 100)}>显示更多</button>
          )}
        </details>
      )}
    </div>
  );
}

export function Snapshots({
  environments,
  catalog,
  busy,
  send,
}: {
  environments: Environment[];
  catalog: Catalog;
  busy: boolean;
  send: Send;
}) {
  const [selected, setSelected] = useState("");
  const scopes = new Map<string, Scope>();
  for (const e of environments) {
    const entry = { directory: e.directory, scope: e.runtime.scope };
    if (["node_modules", ".venv", "venv"].includes(entry.scope))
      scopes.set(keyOf(entry), entry);
  }
  for (const s of catalog.snapshots)
    scopes.set(keyOf(s), { directory: s.directory, scope: s.scope });
  const slot = scopes.get(selected) ?? [...scopes.values()][0];
  if (!slot)
    return <p>尚未发现可保存的本地 Python 虚拟环境或 npm 安装目录。</p>;
  return (
    <fieldset className="snapshots" disabled={busy}>
      <label>
        组件与环境
        <select
          value={keyOf(slot)}
          onChange={(e) => setSelected(e.target.value)}
        >
          {[...scopes].map(([k, s]) => (
            <option key={k} value={k}>
              {s.directory}　/　{s.scope}
            </option>
          ))}
        </select>
      </label>
      <Timeline key={keyOf(slot)} slot={slot} catalog={catalog} send={send} />
    </fieldset>
  );
}

function Timeline({
  slot,
  catalog,
  send,
}: {
  slot: Scope;
  catalog: Catalog;
  send: Send;
}) {
  const same = (s: Scope) => keyOf(s) === keyOf(slot);
  const snapshots = catalog.snapshots.filter(same),
    profiles = catalog.profiles.filter(same);
  const active = profiles.find((p) => p.active);
  const [name, setName] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [diff, setDiff] = useState<Diff>();
  const [plan, setPlan] = useState<Preview>();
  const [edit, setEdit] = useState<{
    operation: string;
    id: string;
    name: string;
  }>();
  const [remove, setRemove] = useState<{
    type: "snapshot" | "profile";
    id: string;
    name: string;
  }>();
  const selected = snapshots.find((s) => s.id === from) ?? snapshots[0];
  const compareTo = snapshots.find((s) => s.id === to);
  const request: Send = (params, done) => send({ ...slot, ...params }, done);
  const preview = (options: object) =>
    request({ action: "preview", ...options }, (r) => {
      setPlan(r as Preview);
      setDiff(undefined);
    });
  const recent = catalog.events.find(same);
  const pending = catalog.pending.find(same);
  if (plan) {
    const source = snapshots.find((s) => s.id === plan.snapshotId);
    const profile = profiles.find((p) => p.id === plan.profileId);
    return (
      <div className="snapshot-section">
        <h4>
          <ShieldCheck />
          {profile ? "切换到「" + profile.name + "」" : "恢复预览"}
        </h4>
        <p>目标目录　{plan.target}</p>
        <p>来源　{source && describe(source)}</p>
        <Details diff={plan.diff} />
        <p className="warning">
          将
          {plan.diff.to.present
            ? "替换整个环境目录"
            : "移走当前环境目录，恢复到目录不存在的状态"}
          。先保存恢复前快照，原目录保留为同级 .firem-before-*
          副本。请关闭占用环境的程序，勿将副本提交到版本库。
        </p>
        <p>保留项目清单和系统运行时。恢复后会核对文件内容，不执行项目代码。</p>
        <div className="actions">
          {[false, true].map((approve) => (
            <button
              key={String(approve)}
              className={approve ? "primary" : ""}
              onClick={() =>
                request(
                  { action: "decide", planId: plan.planId, approve },
                  () => {
                    setPlan(undefined);
                    setFrom("");
                    setTo("");
                  },
                )
              }
            >
              {approve
                ? profile
                  ? "确认切换方案"
                  : "确认恢复快照"
                : "取消计划"}
            </button>
          ))}
        </div>
        <button onClick={() => setPlan(undefined)}>返回历史</button>
      </div>
    );
  }
  return (
    <>
      <div className="snapshot-section">
        <h4>
          <Camera />
          保存完整快照
        </h4>
        <p>
          保存环境目录、包版本和运行时信息，项目清单仅记录指纹。快照压缩保存在本机，未加密，请先移出敏感文件。
        </p>
        <form
          className="actions"
          onSubmit={(e) => {
            e.preventDefault();
            request({ action: "save", name }, () => {
              setName("");
              setFrom("");
              setDiff(undefined);
            });
          }}
        >
          <input
            required
            maxLength={60}
            aria-label="快照名称"
            value={name}
            placeholder="快照名称，例如 联调通过"
            onChange={(e) => setName(e.target.value)}
          />
          <button disabled={!name.trim()} className="primary">
            保存快照
          </button>
        </form>
        {active && (
          <label>
            <input
              type="checkbox"
              checked={catalog.automatic.some(same)}
              onChange={(e) =>
                request({ action: "automatic", enabled: e.target.checked })
              }
            />
            检查时自动保存变化，保留最近 50 份自动快照
          </label>
        )}
      </div>
      {pending && (
        <div className="snapshot-section">
          <p>
            有一份未确认的预览（{time(pending.created)}
            ）。重新预览会让旧计划失效。
          </p>
          <button
            onClick={() =>
              request({
                action: "decide",
                planId: pending.planId,
                approve: false,
              })
            }
          >
            撤销待审批计划
          </button>
        </div>
      )}
      {!snapshots.length && (
        <p>保存首份快照后即可创建方案、比较历史和恢复环境。</p>
      )}
      {selected && (
        <>
          <div className="snapshot-section">
            <h4>
              <Layers />
              环境方案
            </h4>
            <p>切换前会保存当前环境。复制方案使用该方案最近保存的状态。</p>
            {profiles.map((p) => (
              <div className="profile" key={p.id}>
                <div>
                  <b>{p.name}</b>
                  {!!p.active && <em>当前</em>}
                  <p>{snapshots.find((s) => s.id === p.head)?.name}</p>
                </div>
                {!p.active && (
                  <button onClick={() => preview({ profileId: p.id })}>
                    切换
                  </button>
                )}
                <button
                  title="复制方案"
                  aria-label={"复制方案 " + p.name}
                  onClick={() =>
                    setEdit({
                      operation: "copy",
                      id: p.id,
                      name: p.name + " 副本",
                    })
                  }
                >
                  <Copy />
                </button>
                <button
                  title="重命名"
                  aria-label={"重命名 " + p.name}
                  onClick={() =>
                    setEdit({ operation: "rename", id: p.id, name: p.name })
                  }
                >
                  <Pencil />
                </button>
                {!p.active && (
                  <button
                    aria-label={"删除方案 " + p.name}
                    onClick={() =>
                      setRemove({ type: "profile", id: p.id, name: p.name })
                    }
                  >
                    <Trash2 />
                  </button>
                )}
              </div>
            ))}
            {edit && (
              <form
                className="actions"
                onSubmit={(e) => {
                  e.preventDefault();
                  request(
                    {
                      action: "profile",
                      operation: edit.operation,
                      profileId: edit.id,
                      snapshotId: edit.id,
                      name: edit.name,
                    },
                    () => setEdit(undefined),
                  );
                }}
              >
                <input
                  required
                  maxLength={60}
                  autoFocus
                  aria-label="方案名称"
                  placeholder="方案名称"
                  value={edit.name}
                  onChange={(e) => setEdit({ ...edit, name: e.target.value })}
                />
                <button type="button" onClick={() => setEdit(undefined)}>
                  取消
                </button>
                <button className="primary" disabled={!edit.name.trim()}>
                  保存方案
                </button>
              </form>
            )}
          </div>
          {remove && (
            <div className="snapshot-section">
              <p>
                确认删除
                {remove.type === "profile" ? "方案（保留快照）" : "快照"}「
                {remove.name}」？
              </p>
              <div className="actions">
                <button onClick={() => setRemove(undefined)}>取消</button>
                <button
                  className="danger"
                  onClick={() =>
                    request(
                      remove.type === "profile"
                        ? {
                            action: "profile",
                            operation: "delete",
                            profileId: remove.id,
                            confirm: true,
                          }
                        : {
                            action: "delete",
                            snapshotId: remove.id,
                            confirm: true,
                          },
                      () => {
                        setRemove(undefined);
                        setDiff(undefined);
                      },
                    )
                  }
                >
                  确认删除
                </button>
              </div>
            </div>
          )}
          <div className="snapshot-section">
            <h4>
              <GitCompareArrows />
              历史差异
            </h4>
            <div className="compare">
              <select
                aria-label="起始快照"
                value={selected.id}
                onChange={(e) => {
                  setFrom(e.target.value);
                  setDiff(undefined);
                }}
              >
                {snapshots.map((s) => (
                  <option key={s.id} value={s.id}>
                    {describe(s)}
                  </option>
                ))}
              </select>
              <ArrowRight />
              <select
                aria-label="目标快照"
                value={compareTo?.id ?? ""}
                onChange={(e) => {
                  setTo(e.target.value);
                  setDiff(undefined);
                }}
              >
                <option value="">当前环境</option>
                {snapshots.map((s) => (
                  <option key={s.id} value={s.id}>
                    {describe(s)}
                  </option>
                ))}
              </select>
              <button
                disabled={selected.id === compareTo?.id}
                onClick={() =>
                  request(
                    { action: "compare", from: selected.id, to: compareTo?.id },
                    (r) => setDiff(r as Diff),
                  )
                }
              >
                比较差异
              </button>
            </div>
            {diff && <Details diff={diff} />}
          </div>
          <div className="snapshot-section">
            <h4>
              <History />
              历史快照 · {snapshots.length}
            </h4>
            {recent && (
              <p>
                最近恢复 · {time(recent.created)} ·{" "}
                {recent.status === "restored"
                  ? "已验证"
                  : recent.status === "stale"
                    ? "计划过期"
                    : recent.status === "applying"
                      ? "未完成，需核对"
                      : "失败"}
              </p>
            )}
            {snapshots.map((s) => (
              <div className="snapshot" key={s.id}>
                <b>{s.name}</b>
                <small>
                  {kind[s.kind]} · {time(s.created)} · {s.id.slice(0, 6)}
                </small>
                <p>
                  {describeRuntime(s.summary)} ·{" "}
                  {(s.summary.bytes / 1048576).toFixed(2)} MiB
                </p>
                <div className="actions">
                  <button onClick={() => preview({ snapshotId: s.id })}>
                    <RotateCcw />
                    预览恢复
                  </button>
                  {s.summary.present && (
                    <button
                      onClick={() =>
                        setEdit({ operation: "create", id: s.id, name: "" })
                      }
                    >
                      从此创建方案
                    </button>
                  )}
                  {!profiles.some((p) => p.head === s.id) && (
                    <button
                      aria-label={"删除快照 " + s.name}
                      onClick={() =>
                        setRemove({ type: "snapshot", id: s.id, name: s.name })
                      }
                    >
                      <Trash2 />
                    </button>
                  )}
                </div>
              </div>
            ))}
          </div>
        </>
      )}
    </>
  );
}
