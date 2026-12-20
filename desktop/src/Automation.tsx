import React, { useState, useEffect, useRef } from "react";
import {
  Clock,
  RefreshCw,
  Plus,
  Play,
  Settings2,
  Activity,
} from "lucide-react";
import { call } from "./rpc";
const modes = { manual: "按需", tray: "托盘后台", service: "系统服务" };
const events = { startup: "后台启动", change: "文件变化", timer: "定时检查" };
const actions = {
  index: "更新索引",
  diagnose: "检查依赖",
  inventory: "空间盘点与缓存提醒",
  idle: "闲置休眠提醒",
};
const states: Record<string, string> = {
  queued: "排队中",
  running: "运行中",
  done: "完成",
  warning: "提醒",
  skipped: "跳过",
  failed: "失败",
  cancelled: "已取消",
  interrupted: "中断",
};
const triggers: Record<string, string> = {
  ...events,
  manual: "手动",
  retry: "重试",
  import: "导入组件",
  reconcile: "监听补查",
};
type Rule = {
  id: string;
  name: string;
  enabled: boolean;
  trigger: keyof typeof events;
  action: keyof typeof actions;
  target: string;
  minutes: number;
  threshold: number;
};
type Settings = { mode: keyof typeof modes; debounce: number; rules: Rule[] };
type Job = {
  id: number;
  rule: string;
  label: string;
  project: string;
  directory: string;
  state: string;
  trigger: string;
  created: number;
  note: string | null;
};
type Report = {
  revision: string;
  settings: Settings;
  status: {
    online: boolean;
    worker: string;
    watching: boolean;
    warning: string;
    heartbeat: number;
  };
  pending: number;
  due: Record<string, number>;
  jobs: Job[];
};
const date = (n: number) => new Date(n * 1000).toLocaleString("zh-CN");
const options = (o: Record<string, string>) =>
  Object.entries(o).map(([k, v]) => (
    <option key={k} value={k}>
      {v}
    </option>
  ));
export function Automation({
  projects,
  busy,
  run,
}: {
  projects: { name: string; id: string }[];
  busy: boolean;
  run: (label: string, work: () => Promise<void>) => Promise<void>;
}) {
  const [data, setData] = useState<Report>();
  const [edit, setEdit] = useState<Rule>();
  const [removing, setRemoving] = useState("");
  const [alerts, setAlerts] = useState(false);
  const [delay, setDelay] = useState<number>();
  const [notice, setNotice] = useState("");
  const generation = useRef(0);
  function request(action = "list", params: object = {}) {
    const n = ++generation.current;
    void run(action === "run" ? "执行规则" : "同步自动化", async () => {
      setNotice("");
      const result = await call<Report>("automation", {
        action,
        revision: data?.revision,
        ...params,
      });
      if (generation.current !== n) return;
      setData(result);
      setEdit(undefined);
      setRemoving("");
      setDelay(undefined);
      if (action === "save") setNotice("自动化设置已保存");
      if (action === "run" && !result.pending && !result.jobs.length)
        setNotice("没有符合条件的已导入组件");
    });
  }
  useEffect(() => request(), []);
  useEffect(() => {
    if (
      !data ||
      data.settings.mode === "manual" ||
      busy ||
      edit ||
      removing ||
      delay != null
    )
      return;
    const n = generation.current;
    const interval = setInterval(async () => {
      if (document.hidden) return;
      try {
        const fresh = await call<Report>("automation", { action: "list" });
        if (n === generation.current) setData(fresh);
      } catch {
        /* The desktop serializes foreground requests. Retry at the next tick. */
      }
    }, 4000);
    return () => clearInterval(interval);
  }, [data?.settings.mode, busy, edit, removing, delay]);
  if (!data)
    return (
      <button disabled={busy} onClick={() => request()}>
        读取自动化设置
      </button>
    );
  const { settings, status, jobs } = data;
  const manual = settings.mode === "manual";
  const online = status.online && status.worker === settings.mode;
  const target = (id: string) =>
    id === "*"
      ? "全部项目"
      : id === "favorites"
        ? "仅收藏"
        : (projects.find((p) => p.id === id)?.name ?? "项目已移除");
  const save = (patch: Partial<Settings>) =>
    request("save", { settings: { ...settings, ...patch } });
  function put(rule: Rule) {
    const rules = settings.rules.some((r) => r.id === rule.id)
      ? settings.rules.map((r) => (r.id === rule.id ? rule : r))
      : [...settings.rules, rule];
    save({ rules });
  }
  function patch(update: Partial<Rule>) {
    setEdit({ ...edit!, ...update });
  }
  const filtered = jobs.filter(
    (j) => !alerts || ["failed", "interrupted", "warning"].includes(j.state),
  );
  return (
    <div className="resources automation">
      <div className="spaceActions">
        <h2>后台与自动化</h2>
        <button disabled={busy || !!edit} onClick={() => request()}>
          <RefreshCw />
          刷新任务
        </button>
      </div>
      {notice && <div className="message">{notice}</div>}
      <div className="resourceCard">
        <div className="spaceActions">
          <strong>
            <Activity />
            {manual ? "按需运行" : online ? "后台运行中" : "等待后台连接"}
          </strong>
          {status.heartbeat && <small>上次响应 {date(status.heartbeat)}</small>}
        </div>
        <div className="snapshot-tabs">
          {Object.entries(modes).map(([k, label]) => (
            <button
              key={k}
              aria-pressed={k === settings.mode}
              disabled={busy || !!edit}
              onClick={() => {
                if (k !== settings.mode) save({ mode: k as Settings["mode"] });
              }}
            >
              {label}
            </button>
          ))}
        </div>
        <p>
          {
            {
              manual:
                "仅执行手动发起的任务。启用托盘后台可自动监听文件并定时检查。",
              tray: "关闭窗口后仍在托盘运行。退出应用或切换工作区后停止当前监听。",
              service:
                "需另行部署受限账户的 FIREM Windows 服务。选择此模式不会安装或启动系统服务。",
            }[settings.mode]
          }
        </p>
        <p>
          后台只检查已导入的组件。休眠项目跳过环境更新。清理、安装、休眠和源码外发仍需审批。
        </p>
        <div className="spaceActions">
          <strong>
            {online && status.watching ? "文件监听中" : "未监听"} ·{" "}
            {data.pending} 个待完成任务
          </strong>
          <label>
            防抖间隔
            <input
              type="number"
              aria-label="防抖间隔"
              min={200}
              max={10000}
              disabled={busy || !!edit}
              value={delay ?? settings.debounce}
              onChange={(e) => setDelay(Number(e.target.value))}
            />
            毫秒
          </label>
          {delay != null && (
            <button
              disabled={busy || delay < 200 || delay > 10000}
              onClick={() => save({ debounce: delay })}
            >
              应用间隔
            </button>
          )}
        </div>
        {status.warning && <p className="warning">{status.warning}</p>}
      </div>
      <div className="spaceActions">
        <h3>自动化规则</h3>
        <button
          disabled={busy || !!edit || settings.rules.length >= 40}
          className="primary"
          onClick={() => {
            setEdit({
              id: crypto.randomUUID(),
              name: "",
              trigger: "timer",
              action: "diagnose",
              enabled: true,
              minutes: 1440,
              threshold: 1,
              target: "*",
            });
            setRemoving("");
          }}
        >
          <Plus />
          新增规则
        </button>
      </div>
      {edit ? (
        <form
          className="resourceCard"
          onSubmit={(e) => {
            e.preventDefault();
            put(edit);
          }}
        >
          <fieldset disabled={busy}>
            <label>
              规则名称
              <input
                aria-label="规则名称"
                required
                maxLength={60}
                value={edit.name}
                onChange={(e) => patch({ name: e.target.value })}
              />
            </label>
            <div className="autoGrid">
              <label>
                触发事件
                <select
                  value={edit.trigger}
                  onChange={(e) => {
                    const trigger = e.target.value as Rule["trigger"];
                    patch({
                      trigger,
                      ...(trigger === "change" &&
                      ["idle", "inventory"].includes(edit.action)
                        ? { action: "index" }
                        : {}),
                    });
                  }}
                >
                  {options(events)}
                </select>
              </label>
              <label>
                执行动作
                <select
                  value={edit.action}
                  onChange={(e) => {
                    const action = e.target.value as Rule["action"];
                    patch({
                      action,
                      threshold:
                        action === "idle"
                          ? 60
                          : action === "inventory"
                            ? 10240
                            : 1,
                      target: action === "inventory" ? "*" : edit.target,
                    });
                  }}
                >
                  {options(
                    edit.trigger === "change"
                      ? { index: actions.index, diagnose: actions.diagnose }
                      : actions,
                  )}
                </select>
              </label>
              <label>
                适用范围
                <select
                  disabled={edit.action === "inventory"}
                  value={edit.target}
                  onChange={(e) => patch({ target: e.target.value })}
                >
                  <option value="*">全部项目</option>
                  <option value="favorites">仅收藏</option>
                  {projects.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
              </label>
              {edit.trigger === "timer" && (
                <label>
                  间隔（分钟）
                  <input
                    type="number"
                    min={1}
                    max={43200}
                    value={edit.minutes}
                    onChange={(e) => patch({ minutes: Number(e.target.value) })}
                  />
                </label>
              )}
              {["idle", "inventory"].includes(edit.action) && (
                <label>
                  {edit.action === "idle"
                    ? "无活动天数"
                    : "可清缓存阈值（MiB）"}
                  <input
                    type="number"
                    min={1}
                    max={edit.action === "idle" ? 3650 : 1048576}
                    value={edit.threshold}
                    onChange={(e) =>
                      patch({ threshold: Number(e.target.value) })
                    }
                  />
                </label>
              )}
            </div>
            <div className="spaceActions">
              <button type="button" onClick={() => setEdit(undefined)}>
                取消
              </button>
              <button className="primary" disabled={!edit.name.trim()}>
                保存规则
              </button>
            </div>
          </fieldset>
        </form>
      ) : (
        settings.rules.map((r) => (
          <div className="autoRule" key={r.id}>
            <div>
              <strong>
                <input
                  type="checkbox"
                  aria-label={"启用" + r.name}
                  checked={r.enabled}
                  disabled={busy}
                  onChange={() => put({ ...r, enabled: !r.enabled })}
                />
                {r.name}
              </strong>
              <p>
                {r.trigger === "timer"
                  ? "每 " + r.minutes + " 分钟"
                  : events[r.trigger]}{" "}
                · {target(r.target)} · {actions[r.action]}{" "}
                {r.action === "idle"
                  ? r.threshold + " 天"
                  : r.action === "inventory"
                    ? r.threshold + " MiB"
                    : ""}
              </p>
              {!manual && data.due[r.id] && (
                <small>下次检查 {date(data.due[r.id])}</small>
              )}
            </div>
            {removing === r.id ? (
              <>
                <button disabled={busy} onClick={() => setRemoving("")}>
                  取消
                </button>
                <button
                  disabled={busy}
                  className="danger"
                  onClick={() =>
                    save({ rules: settings.rules.filter((x) => x.id !== r.id) })
                  }
                >
                  确认删除规则
                </button>
              </>
            ) : (
              <>
                <button
                  disabled={busy || !r.enabled || (!manual && !online)}
                  onClick={() => request("run", { ruleId: r.id })}
                >
                  <Play />
                  {r.action === "index" ? "重建索引" : "立即执行"}
                </button>
                <button disabled={busy} onClick={() => setEdit(r)}>
                  <Settings2 />
                  编辑
                </button>
                <button disabled={busy} onClick={() => setRemoving(r.id)}>
                  删除
                </button>
              </>
            )}
          </div>
        ))
      )}
      <div className="spaceActions">
        <h3>任务记录</h3>
        <label>
          <input
            type="checkbox"
            checked={alerts}
            onChange={() => setAlerts(!alerts)}
          />
          仅提醒与异常
        </label>
      </div>
      {!filtered.length && <p>暂无匹配的任务记录</p>}
      {filtered.map((j) => (
        <div key={j.id} className="autoRule">
          <div>
            <strong>
              <Clock />
              {j.label} · {j.directory || "工作区"}
            </strong>
            <p>
              {date(j.created)} · {triggers[j.trigger]}{" "}
              {j.note && " · " + j.note}
            </p>
          </div>
          <b className={j.state}>{states[j.state]}</b>
          {j.state === "queued" && (
            <button
              disabled={busy}
              onClick={() => request("cancel", { jobId: j.id })}
            >
              取消任务
            </button>
          )}
          {["failed", "interrupted"].includes(j.state) &&
            settings.rules.some((r) => r.enabled && r.id === j.rule) && (
              <button
                disabled={busy || (!manual && !online)}
                onClick={() =>
                  request("retry", { ruleId: j.rule, jobId: j.id })
                }
              >
                重试
              </button>
            )}
        </div>
      ))}
    </div>
  );
}
