import React, { useState } from "react";
import { call } from "./rpc";
import { Archive, FolderInput, ShieldCheck } from "lucide-react";

type Preview = {
  token: string;
  rules: number;
  blocked: boolean;
  rows: {
    id: string;
    source: string;
    target: string;
    components: string[];
    errors: string[];
  }[];
};
type Update = {
  testKey: boolean;
  filename: string;
  current: string;
  version: string;
  newer: boolean;
  sha256: string;
};
export function Maintenance({
  root,
  busy,
  run,
  reload,
}: {
  root: string;
  busy: boolean;
  run: (task: string, work: () => Promise<void>) => void;
  reload: () => Promise<void>;
}) {
  const [path, setPath] = useState("");
  const [mapping, setMapping] = useState<Record<string, string>>({});
  const [copy, setCopy] = useState(false);
  const [rules, setRules] = useState(false);
  const [preview, setPreview] = useState<Preview>();
  const [dirty, setDirty] = useState(false);
  const [notice, setNotice] = useState("");
  const [update, setUpdate] = useState<Update>();
  async function check(pick: boolean, apply = false) {
    setNotice("");
    setDirty(true);
    let file = path;
    if (pick) {
      const chosen = await call<{ path: string } | null>("pickBackup");
      if (!chosen) return;
      file = chosen.path;
      setPath(file);
      setPreview(undefined);
      setMapping({});
      setCopy(false);
      setRules(false);
    }
    const data = await call<Preview>("migration", {
      op: apply ? "apply" : "preview",
      path: file,
      mapping: pick ? {} : mapping,
      copy: !pick && copy,
      rules: !pick && rules,
      confirm: apply,
      token: preview?.token,
    });
    if (apply) {
      setPreview(undefined);
      setPath("");
      setNotice(
        "已恢复 " + data.rows.length + " 个项目。请在项目库重新探测本机环境。",
      );
      await reload();
    } else {
      setPreview(data);
      setDirty(false);
    }
  }
  return (
    <div className="resources automation maintenance">
      <h2>迁移与更新</h2>
      {notice && <div className="message">{notice}</div>}
      <div className="resourceCard">
        <strong>
          <Archive /> 工作区备份
        </strong>
        <p>
          保存项目标识、相对路径、分组、标签、收藏及自动化规则。请单独迁移项目文件。备份不含凭据、授权、快照和依赖缓存。
        </p>
        <div className="spaceActions">
          <button
            disabled={busy}
            onClick={() =>
              run("导出配置", async () => {
                setNotice("");
                const data = await call<{ count: number; path: string } | null>(
                  "backup",
                );
                if (data)
                  setNotice("已导出 " + data.count + " 个项目 · " + data.path);
              })
            }
          >
            导出到新文件
          </button>
        </div>
      </div>
      <div className="resourceCard">
        <strong>
          <FolderInput /> 恢复到当前工作区
        </strong>
        <p>{root}</p>
        <p>
          先将项目文件放入尚未导入项目的工作区，选择备份后可调整相对路径。使用 /
          分隔目录，根目录填 .
        </p>
        <div className="spaceActions">
          <button
            disabled={busy}
            onClick={() => run("读取备份", () => check(true))}
          >
            选择备份
          </button>
          <small>{path}</small>
        </div>
        {preview && (
          <>
            <div className="spaceActions">
              <label>
                <input
                  disabled={busy}
                  type="checkbox"
                  checked={copy}
                  onChange={(e) => {
                    setCopy(e.target.checked);
                    setDirty(true);
                  }}
                />
                作为副本创建新标识
              </label>
              {!!preview.rules && (
                <label>
                  <input
                    disabled={busy}
                    type="checkbox"
                    checked={rules}
                    onChange={(e) => {
                      setRules(e.target.checked);
                      setDirty(true);
                    }}
                  />
                  导入 {preview.rules} 条规则（全部停用）
                </label>
              )}
            </div>
            {preview.rows.map((row) => (
              <div key={row.id} className="migrationRow">
                <span>
                  {row.source} · {row.components.length} 个组件
                </span>
                <input
                  aria-label={row.source + " 的目标路径"}
                  disabled={busy}
                  value={mapping[row.id] ?? row.target}
                  onChange={(e) => {
                    setMapping({ ...mapping, [row.id]: e.target.value });
                    setDirty(true);
                  }}
                />
                {!dirty && row.errors.length > 0 && (
                  <small role="alert">{row.errors.join(" / ")}</small>
                )}
              </div>
            ))}
            <div className="spaceActions">
              <button
                disabled={busy}
                onClick={() => run("检查映射", () => check(false))}
              >
                重新预览
              </button>
              <button
                className="primary"
                disabled={busy || dirty || preview.blocked}
                onClick={() => run("恢复索引", () => check(false, true))}
              >
                确认恢复 {preview.rows.length} 个项目
              </button>
              {dirty
                ? "映射或选项已修改，请重新预览"
                : preview.blocked
                  ? "请解决路径或标识冲突"
                  : "检查通过"}
            </div>
          </>
        )}
      </div>
      <div className="resourceCard">
        <strong>
          <ShieldCheck /> 离线检查更新
        </strong>
        <p>
          选择 EXE 安装包或 ZIP 便携包，同目录需有对应的 .sig
          文件。仅检查签名、版本和文件完整性，不启动安装。
        </p>
        <div className="spaceActions">
          <button
            disabled={busy}
            onClick={() =>
              run("验证更新", async () => {
                setUpdate(undefined);
                setUpdate(await call<Update>("verify"));
              })
            }
          >
            选择更新包
          </button>
        </div>
        {update && (
          <p role="status">
            {update.testKey
              ? "测试密钥验证通过，仅限同批次验收"
              : "更新签名验证通过"}{" "}
            · {update.filename} · 当前 {update.current} ·{" "}
            {update.newer ? "有新版本" : "没有更高版本"}
            <br />
            SHA-256 {update.sha256}
          </p>
        )}
      </div>
    </div>
  );
}
