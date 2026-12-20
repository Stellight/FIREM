import { prepareIndex, selectPage, type Card, type Index } from "./library";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { call, manageMemory } from "./rpc";
import {
  Archive,
  Workflow,
  Plug,
  Layers,
  ScanLine,
  FolderOpen,
  ChevronRight,
  Search,
  ShieldCheck,
  FolderKanban,
  ArrowRight,
  Plus,
  RefreshCw,
  LoaderCircle,
  Check,
  X,
  Monitor,
  Boxes,
  HardDrive,
  Star,
  AlertCircle,
  FolderSearch,
  PanelLeft,
} from "lucide-react";
import { Firefly, Landscape } from "./Art";
import "./style.css";
const Maintenance = React.lazy(() =>
  import("./Maintenance").then((m) => ({ default: m.Maintenance })),
);
const Automation = React.lazy(() =>
  import("./Automation").then((m) => ({ default: m.Automation })),
);
const Mcp = React.lazy(() => import("./Mcp").then((m) => ({ default: m.Mcp })));
const Resources = React.lazy(() =>
  import("./Resources").then((m) => ({ default: m.Resources })),
);

const Project = React.lazy(() =>
  import("./Project").then((m) => ({ default: m.Project })),
);
const reasons: Record<string, string> = {
  unavailable: "未连接，请确认已启动 Everything 桌面端",
  unsupported: "此路径或平台不支持索引查询",
  limit: "匹配结果过多",
  invalid: "索引响应异常",
  timeout: "查询超时",
  empty: "未找到可用候选",
};
type Component = {
  directory: string;
  project: string;
  evidence: Record<string, string[]>;
};
export type Saved = Component & {
  sleeping: boolean;
  id: string;
  checkedAt: number;
  tags: string[];
  favorite: boolean;
};

type Selection = Pick<Component, "directory" | "project">;
const request = <T,>(action: string, components?: Selection[]) =>
  call<T>(action, { components });
const name = (path: string) =>
  path.split(/[\\/]/).filter(Boolean).pop() || path;
const kinds = (c: Component) => Object.keys(c.evidence);
function Badges({ values }: { values: string[] }) {
  return (
    <div className="badges">
      {values.map((k) => (
        <span key={k} data-kind={k}>
          {k}
        </span>
      ))}
    </div>
  );
}

const ProjectCard = React.memo(function ProjectCard({
  item,
  path,
  open,
}: {
  item: Card;
  path: string;
  open: (id: string) => void;
}) {
  return (
    <button className="card" onClick={() => open(item.id)}>
      {item.favorite ? (
        <Star className="gold" fill="currentColor" aria-label="已收藏" />
      ) : (
        <FolderKanban />
      )}
      <h4>
        {name(path)}
        {item.sleeping && " · 休眠中"}
      </h4>
      <ChevronRight />
      <p>{path}</p>
      <Badges values={item.kinds} />
      {!!item.tags.length && (
        <div className="tags">
          {item.tags.map((t) => (
            <span key={t}>#{t}</span>
          ))}
        </div>
      )}
      <div>{item.count} 个组件</div>
    </button>
  );
});

function ProjectGrid({
  items,
  label,
  open,
}: {
  items: Card[];
  label: (path: string) => string;
  open: (id: string) => void;
}) {
  const [limit, setLimit] = useState(12);
  const more = useRef<HTMLButtonElement>(null);
  const hasMore = limit < items.length;
  useEffect(() => setLimit(12), [items]);
  useEffect(() => {
    const node = more.current;
    if (!node || !hasMore) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting))
          setLimit((current) => (current === limit ? limit + 12 : current));
      },
      { rootMargin: "240px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [limit, hasMore]);
  return (
    <>
      <div className="cards">
        {items.slice(0, limit).map((item, slot) => (
          <ProjectCard
            key={slot}
            item={item}
            path={label(item.project)}
            open={open}
          />
        ))}
      </div>
      {hasMore && (
        <button
          ref={more}
          aria-label="展开本页剩余项目"
          onClick={() => setLimit(60)}
        >
          显示本页剩余 {items.length - limit} 个项目
        </button>
      )}
    </>
  );
}

function App() {
  const [index, setIndex] = useState<Index>();
  const [accelerated, setAccelerated] = useState(false);
  const [instance, setInstance] = useState("");
  const [origin, setOrigin] = useState("");
  const [preview, setPreview] = useState<Component[]>();
  const [groups, setGroups] = useState(new Set<string>());
  const [selected, setSelected] = useState(new Set<string>());
  const [maintenance, setMaintenance] = useState(false);
  const [automation, setAutomation] = useState(false);
  const [mcp, setMcp] = useState(false);
  const [resources, setResources] = useState(false);
  const [discover, setDiscover] = useState(false);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [detail, setDetail] = useState<Saved[]>();
  const [onlyFavorites, setOnlyFavorites] = useState(false);
  const [tag, setTag] = useState("");
  const [offset, setOffset] = useState(0);
  const area = useRef<HTMLElement>(null);
  function page(next: number) {
    setOffset(next);
    area.current?.scrollTo(0, 0);
  }
  useEffect(() => {
    page(0);
  }, [index?.workspace, query, tag, onlyFavorites, discover]);
  const [collapsed, setCollapsed] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const root = index?.workspace;
  const label = (dir: string) => (dir === "." ? name(root || ".") : dir);
  const library = useMemo(() => index?.projects ?? [], [index]);
  const tags = useMemo(
    () => [...new Set(library.flatMap((p) => p.tags))].sort(),
    [library],
  );
  const [cached, setCached] = useState(new Map<string, string>());
  async function members(id: string) {
    const { components } = await call<{ components: Saved[] }>("members", {
      id,
    });
    if (!components.length) throw Error("项目已移除，请刷新项目库");
    return components;
  }
  const openProject = React.useCallback(
    (id: string) => {
      void run("读取项目", async () => setDetail(await members(id)));
    },
    [busy],
  );
  function go(scan: boolean) {
    setMaintenance(false);
    setAutomation(false);
    setMcp(false);
    setResources(false);
    if (!scan && selected.size === 0) {
      setPreview(undefined);
      setCached(new Map());
      setGroups(new Set());
      setSelected(new Set());
      setOrigin("");
    }
    setDiscover(scan);
    setQuery("");
    setDetail(undefined);
    setNotice("");
    setError("");
  }
  async function run(task: string, work: () => Promise<void>) {
    if (busy) return;
    setBusy(task);
    setError("");
    setNotice("");
    try {
      await work();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy("");
    }
  }
  async function list() {
    const data = await request<Index | null>("list");
    if (data) setIndex(prepareIndex(data));
  }
  useEffect(() => {
    void run("读取索引", async () => {
      const data = await request<(Index & { initialView?: string }) | null>(
        "list",
      );
      if (!data) return;
      setIndex(prepareIndex(data));
      const view = data.initialView;
      if (view === "resources") setResources(true);
      if (view === "automation") setAutomation(true);
      if (view === "mcp") setMcp(true);
      if (view === "maintenance") setMaintenance(true);
      const project = data.projects.find((p) => p.id === view);
      if (project) setDetail(await members(project.id));
    });
    const keys = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key === "k") {
        e.preventDefault();
        search.current?.focus();
      }
      if (e.key === "Escape") setDetail(undefined);
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);
  const browsing =
    !!index && !detail && !maintenance && !automation && !mcp && !resources;
  useEffect(() => manageMemory(browsing), [browsing]);
  function scan() {
    return run("正在扫描", async () => {
      if (!root) {
        const next = await request<Index | null>("choose");
        if (!next) return;
        setIndex(prepareIndex(next));
        setOnlyFavorites(false);
        setTag("");
        await refresh();
        return;
      }
      await refresh();
    });
  }
  async function refresh() {
    go(true);
    setOffset(0);
    setPreview(undefined);
    setCached(new Map());
    setSelected(new Set());
    const {
      components,
      skipped,
      source: backend,
      fallback,
    } = await call<{
      source: string;
      fallback?: string;
      components: Component[];
      skipped: number;
    }>("scan", {
      everything: accelerated,
      instance: accelerated ? instance.trim() : "",
    });
    setOrigin(
      backend === "everything"
        ? "Everything 已连接 · 已核实索引候选，索引可能滞后"
        : fallback
          ? "Everything " + (reasons[fallback] ?? "不可用") + "，已使用原生扫描"
          : "原生扫描",
    );
    if (skipped)
      setNotice(
        "已跳过 " + skipped + " 个无权访问或已消失的目录。可继续导入其他项目。",
      );
    const allowed = new Set(
      components.flatMap((c) => [c.directory, c.project]),
    );
    setGroups(allowed);
    const existing = new Map(
      (await call<{ groups: [string, string][] }>("groups")).groups,
    );
    setCached(existing);
    setPreview(
      components.map((c) => {
        const group = existing.get(c.directory);
        return group && allowed.has(group) ? { ...c, project: group } : c;
      }),
    );
  }
  function choose() {
    void run("选择工作区", async () => {
      const next = await request<Index | null>("choose");
      if (!next) return;
      setIndex(prepareIndex(next));
      setGroups(new Set());
      setAccelerated(false);
      setInstance("");
      setOnlyFavorites(false);
      setTag("");
      setPreview(undefined);
      setCached(new Map());
      setSelected(new Set());
      go(false);
    });
  }
  function save() {
    void run("正在导入", async () => {
      const choices = preview!
        .filter((c) => selected.has(c.directory))
        .map(({ directory, project }) => ({ directory, project }));
      const result = await request<{ imported: number }>("import", choices);
      go(false);
      setSelected(new Set());
      setGroups(new Set());
      setPreview(undefined);
      setCached(new Map());
      setNotice("已导入 " + result.imported + " 个组件");
      await list();
    });
  }
  const needle = query.trim().toLowerCase();
  const matches = (c: Component) =>
    [
      c.directory,
      label(c.project),
      ...kinds(c),
      ...Object.values(c.evidence).flat(),
    ].some((s) => s.toLowerCase().includes(needle));
  const visible = discover
    ? (needle ? preview?.filter(matches) : preview) || []
    : [];
  function parents(directory: string) {
    const parts = directory.split("/");
    const choices = directory !== "." && groups.has(".") ? ["."] : [];
    for (let i = 1; i <= parts.length; i++) {
      const path = parts.slice(0, i).join("/");
      if (groups.has(path)) choices.push(path);
    }
    return choices;
  }
  const cards = useMemo(
    () =>
      selectPage(discover ? [] : library, needle, tag, onlyFavorites, offset),
    [discover, library, needle, tag, onlyFavorites, offset],
  );
  const total = discover ? visible.length : cards.total;
  const start = offset < total ? offset : 0;
  const checked =
    visible.length > 0 && visible.every((c) => selected.has(c.directory));
  function toggle(items: Component[], on: boolean) {
    const next = new Set(selected);
    for (const c of items)
      on ? next.add(c.directory) : next.delete(c.directory);
    setSelected(next);
  }
  const scanMode = (
    <div className="scanMode">
      <label>
        <input
          type="checkbox"
          disabled={!!busy}
          checked={accelerated}
          onChange={(e) => setAccelerated(e.target.checked)}
        />
        使用 Everything 加速
      </label>
      {accelerated && (
        <input
          aria-label="Everything 实例名"
          disabled={!!busy}
          maxLength={80}
          placeholder="默认实例（可选填名称）"
          value={instance}
          onChange={(e) => setInstance(e.target.value)}
        />
      )}
    </div>
  );
  const primary = (
    <button className="primary" disabled={!!busy} onClick={scan}>
      {root ? <ScanLine /> : <FolderOpen />}
      {root ? "扫描工作区" : "选择工作区"}
      <ArrowRight />
    </button>
  );
  return (
    <div className={collapsed ? "shell compact" : "shell"}>
      <aside>
        <strong>
          <Firefly />
          <b>FIREM</b>
        </strong>
        <button
          className="workspace"
          onClick={choose}
          disabled={!!busy}
          title={root || "选择工作区"}
        >
          <FolderOpen />
          <b>{root ? name(root) : "选择工作区"}</b>
          <ChevronRight />
        </button>
        <small>工作台</small>
        <button
          disabled={!!busy}
          title="项目库"
          className={
            !maintenance && !automation && !mcp && !resources && !discover
              ? "active"
              : ""
          }
          onClick={() => {
            go(false);
            void run("刷新项目索引", list);
          }}
        >
          <Layers />
          <b>项目库</b>
          <em>{library.length}</em>
        </button>
        <button
          disabled={!!busy}
          title="发现项目"
          className={discover ? "active" : ""}
          onClick={() => go(true)}
        >
          <ScanLine />
          <b>发现项目</b>
          {preview && <em>{preview.length}</em>}
        </button>
        <button
          title="资源中心"
          disabled={!!busy || !root}
          className={resources ? "active" : ""}
          onClick={() => {
            go(false);
            setResources(true);
          }}
        >
          <HardDrive />
          <b>资源中心</b>
        </button>
        <button
          title="MCP 接入"
          disabled={!!busy || !root}
          className={mcp ? "active" : ""}
          onClick={() => {
            go(false);
            setMcp(true);
          }}
        >
          <Plug />
          <b>MCP 接入</b>
        </button>
        <button
          title="后台与自动化"
          disabled={!!busy || !root}
          className={automation ? "active" : ""}
          onClick={() => {
            go(false);
            setAutomation(true);
          }}
        >
          <Workflow />
          <b>后台与自动化</b>
        </button>
        <div className="spacer" />
        <button
          title="迁移与更新"
          disabled={!!busy || !root}
          className={maintenance ? "active" : ""}
          onClick={() => {
            go(false);
            setMaintenance(true);
          }}
        >
          <Archive />
          <b>迁移与更新</b>
        </button>
        <div className="tray">
          <Monitor />
          <b>关闭窗口后驻留托盘</b>
        </div>
      </aside>
      <main>
        <header>
          <button title="切换侧栏" onClick={() => setCollapsed(!collapsed)}>
            <PanelLeft />
          </button>
          <span>工作台</span>
          <ChevronRight />
          {maintenance
            ? "迁移与更新"
            : automation
              ? "后台与自动化"
              : mcp
                ? "MCP 接入"
                : resources
                  ? "资源中心"
                  : discover
                    ? "发现项目"
                    : "项目库"}
          <div className="spacer" />
          {root && !mcp && !automation && !maintenance && (
            <label className="search">
              <Search />
              <input
                ref={search}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={
                  resources
                    ? "搜索项目或资源路径"
                    : discover
                      ? "搜索名称、路径或技术栈"
                      : "搜索项目、技术栈或标签"
                }
              />
              {query ? (
                <button onClick={() => setQuery("")}>
                  <X />
                </button>
              ) : (
                <kbd>Ctrl K</kbd>
              )}
            </label>
          )}
        </header>
        <section ref={area}>
          {error && (
            <div className="message error" role="alert">
              <AlertCircle />
              {error}
              <button onClick={() => setError("")}>
                <X />
              </button>
            </div>
          )}
          {notice && (
            <div className="message">
              <Check />
              {notice}
              <button onClick={() => setNotice("")}>
                <X />
              </button>
            </div>
          )}
          {maintenance ? (
            <Maintenance
              key={root}
              root={root!}
              busy={!!busy}
              run={run}
              reload={list}
            />
          ) : automation ? (
            <Automation
              projects={library.map((p) => ({
                id: p.id,
                name: label(p.project),
              }))}
              busy={!!busy}
              run={run}
            />
          ) : mcp ? (
            <Mcp
              projects={library.map((p) => ({
                id: p.id,
                name: label(p.project),
              }))}
              busy={!!busy}
              run={run}
            />
          ) : resources ? (
            <Resources
              reload={list}
              query={query}
              label={label}
              busy={!!busy}
              run={run}
            />
          ) : !root ||
            (!discover && !library.length) ||
            (discover && !preview) ? (
            <>
              <article>
                <Landscape />
                <div className="intro">
                  <small>
                    FIREM　/　{discover ? "DISCOVERY" : "WORKSPACE"}
                  </small>
                  <h1>
                    {discover
                      ? "发现项目"
                      : root
                        ? "工作区已就绪"
                        : "欢迎使用 FIREM"}
                  </h1>
                  <p>
                    {root
                      ? "扫描工作区，预览识别到的项目和组件。"
                      : "选择一个本地文件夹，开始管理你的开发项目。"}
                  </p>
                  {root && <code title={root}>{root}</code>}
                  {scanMode}
                  {primary}
                </div>
              </article>
              <h3>从工作区到项目库</h3>
              <div className="steps">
                {(
                  [
                    [FolderSearch, "扫描目录", "识别清单、仓库和独立脚本"],
                    [Boxes, "核对组件", "查看识别依据，调整项目分组"],
                    [ShieldCheck, "选择导入", "仅写入本地索引，保留原始文件"],
                  ] as const
                ).map(([Icon, title, desc], i) => (
                  <div key={title}>
                    <Icon />
                    <em>0{i + 1}</em>
                    <h4>{title}</h4>
                    <p>{desc}</p>
                  </div>
                ))}
              </div>
            </>
          ) : (
            <>
              <div className="title">
                <div>
                  <h2>{discover ? "扫描预览" : "项目库"}</h2>
                  <p title={root}>{root}</p>
                </div>
                {discover ? (
                  <button disabled={!!busy} onClick={scan}>
                    <RefreshCw />
                    重新扫描
                  </button>
                ) : (
                  <button className="primary" disabled={!!busy} onClick={scan}>
                    <Plus />
                    发现项目
                  </button>
                )}
              </div>
              {discover ? (
                <>
                  {scanMode}
                  <small role="status">{origin}</small>
                  <div className="tools">
                    <label>
                      <input
                        type="checkbox"
                        checked={checked}
                        disabled={!visible.length || !!busy}
                        onChange={(e) => toggle(visible, e.target.checked)}
                      />
                      全选当前结果
                    </label>
                    共 {visible.length} 个组件
                    <div className="spacer" />
                    <button
                      className="primary"
                      disabled={!selected.size || !!busy}
                      onClick={save}
                    >
                      导入所选 ({selected.size})
                    </button>
                  </div>
                  {visible.slice(start, start + 60).map((c) => (
                    <div className="candidate" key={c.directory}>
                      <input
                        type="checkbox"
                        aria-label={c.directory}
                        checked={selected.has(c.directory)}
                        disabled={!!busy}
                        onChange={(e) => toggle([c], e.target.checked)}
                      />
                      <div className="grow">
                        <h4>
                          {label(c.directory)}
                          {cached.has(c.directory) && <small>已导入</small>}
                        </h4>
                        <p>{Object.values(c.evidence).flat().join(" · ")}</p>
                      </div>
                      <Badges values={kinds(c)} />
                      <label>
                        所属项目
                        <select
                          disabled={!!busy}
                          value={c.project}
                          onChange={(e) =>
                            setPreview(
                              preview!.map((item) =>
                                item === c
                                  ? { ...c, project: e.target.value }
                                  : item,
                              ),
                            )
                          }
                        >
                          {parents(c.directory).map((d) => (
                            <option value={d} key={d}>
                              {label(d)}
                            </option>
                          ))}
                        </select>
                      </label>
                    </div>
                  ))}
                </>
              ) : (
                <>
                  <div className="filters">
                    <button
                      aria-pressed={onlyFavorites}
                      onClick={() => setOnlyFavorites(!onlyFavorites)}
                    >
                      <Star fill={onlyFavorites ? "currentColor" : "none"} />
                      仅看收藏
                    </button>
                    <select
                      aria-label="按标签筛选"
                      value={tag}
                      onChange={(e) => setTag(e.target.value)}
                    >
                      <option value="">全部标签</option>
                      {tags.map((t) => (
                        <option key={t} value={t}>
                          {t}
                        </option>
                      ))}
                    </select>
                    <div className="spacer" />
                    <span>
                      {cards.total} 个项目 · {cards.components} 个组件 ·
                      本地缓存
                    </span>
                  </div>

                  <ProjectGrid
                    key={start}
                    items={cards.items}
                    label={label}
                    open={openProject}
                  />
                </>
              )}
              {total > 60 && (
                <nav className="pageNav" aria-label="结果分页">
                  <button
                    disabled={start === 0}
                    onClick={() => page(start - 60)}
                  >
                    上一页
                  </button>
                  <span>
                    {start + 1}–{Math.min(total, start + 60)} / {total}
                  </span>
                  <button
                    disabled={start + 60 >= total}
                    onClick={() => page(start + 60)}
                  >
                    下一页
                  </button>
                </nav>
              )}
              {!total && (
                <div className="empty">
                  <Search />
                  {query || !discover
                    ? "没有匹配的结果"
                    : "没有发现可导入的组件，请更换工作区。"}
                </div>
              )}
            </>
          )}
        </section>
      </main>
      <footer>
        {busy ? (
          <>
            <LoaderCircle className="spin" />
            {busy}…
          </>
        ) : (
          <>
            <i />
            本地模式
          </>
        )}
        <HardDrive />
        {root || "未选择工作区"}
        <div className="spacer" />
        FIREM v1.0.0-rc.9
      </footer>
      {detail && (
        <Project
          key={detail[0].id}
          items={detail}
          label={label}
          close={() => setDetail(undefined)}
          reload={async (removed) => {
            await list();
            if (!removed) {
              const fresh = await members(detail[0].id);
              setDetail((current) => (current === detail ? fresh : current));
            }
            setTag("");
            setNotice(removed ? "已从项目库移除，源码与环境已保留" : "");
            if (removed) {
              setOnlyFavorites(false);
              setQuery("");
              setDetail(undefined);
              setPreview(undefined);
              setCached(new Map());
              setSelected(new Set());
            }
          }}
        />
      )}
    </div>
  );
}
createRoot(document.getElementById("root")!).render(
  <React.Suspense fallback={<p role="status">正在加载工作台…</p>}>
    <App />
  </React.Suspense>,
);
