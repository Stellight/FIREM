const { execFile } = require("node:child_process");
const path = require("node:path");
const fs = require("node:fs/promises");
const vscode = require("vscode");
const KEY = "firem.connection";

function call(connection, name, args = {}) {
  const { exe, workspace, data, token } = connection;
  return new Promise((resolve, reject) => {
    const fail = () =>
      reject(new Error("FIREM 查询失败，请确认授权范围、有效期与服务路径。"));
    const child = execFile(
      exe,
      [workspace, data, "mcp-call", "firem_" + name],
      {
        cwd: path.dirname(exe),
        windowsHide: true,
        timeout: 20000,
        encoding: "utf8",
        env: { SystemRoot: process.env.SystemRoot, FIREM_MCP_TOKEN: token },
      },
      (err, stdout) => {
        if (err) return fail();
        try {
          resolve(JSON.parse(stdout));
        } catch {
          fail();
        }
      },
    );
    child.stdin.on("error", fail);
    child.stdin.end(JSON.stringify(args) + "\n");
  });
}

async function list(connection, name, args = {}) {
  const items = [];
  let offset = 0;
  do {
    const page = await call(connection, name, { ...args, offset, limit: 100 });
    items.push(...page.items);
    offset = page.nextOffset;
  } while (offset != null);
  return items;
}
const time = (value) =>
  value ? new Date(value * 1000).toLocaleString() : "暂无缓存";

exports.activate = function (context) {
  const out = vscode.window.createOutputChannel("FIREM");
  context.subscriptions.push(out);
  function command(name, fn) {
    context.subscriptions.push(
      vscode.commands.registerCommand("firem." + name, async () => {
        try {
          await fn();
        } catch {
          vscode.window.showErrorMessage(
            "FIREM 操作失败，请检查服务路径、桌面工作区、令牌和依赖诊断权限。",
          );
        }
      }),
    );
  }
  command("connect", async () => {
    const picked = await vscode.window.showOpenDialog({
      title: "选择可信的 FIREM 服务",
      canSelectMany: false,
      filters: { FIREM: ["exe"] },
    });
    if (!picked) return;
    const exe = picked[0].fsPath;
    if (path.basename(exe).toLowerCase() !== "firem-service.exe")
      throw new Error();
    const data = path.join(process.env.LOCALAPPDATA, "dev.firem.desktop");
    const workspace = await fs.readFile(
      path.join(data, "workspace.txt"),
      "utf8",
    );
    const action = await vscode.window.showWarningMessage(
      "将向以下程序提供只读令牌\n" + exe + "\n工作区 " + workspace,
      { modal: true },
      "继续连接",
    );
    if (action !== "继续连接") return;
    const token = await vscode.window.showInputBox({
      prompt: "输入 FIREM 只读授权令牌",
      password: true,
      ignoreFocusOut: true,
    });
    if (!token) return;
    const connection = { exe, workspace, data, token };
    await call(connection, "list_projects", { limit: 1 });
    await context.secrets.store(KEY, JSON.stringify(connection));
    out.clear();
    vscode.window.showInformationMessage(
      "FIREM 已连接。可运行「FIREM 查询项目与环境」。",
    );
  });
  command("disconnect", async () => {
    await context.secrets.delete(KEY);
    out.clear();
    vscode.window.showInformationMessage(
      "已清除本机连接。请在 FIREM 桌面端撤销不再使用的令牌。",
    );
  });
  async function show(diagnose) {
    const raw = await context.secrets.get(KEY);
    if (!raw) {
      vscode.window.showInformationMessage(
        "请先运行「FIREM 连接桌面工作区」。",
      );
      return;
    }
    const c = JSON.parse(raw);
    const projects = await list(c, "list_projects");
    const project = await vscode.window.showQuickPick(
      projects.map((p) => ({ label: p.name, description: p.id, id: p.id })),
      { placeHolder: "选择授权项目" },
    );
    if (!project) return;
    const params = { projectId: project.id };
    const envs = await list(c, "list_environments", params);
    const format = (e) =>
      [e.component, e.kind, e.scope, e.version || "未知版本"].join(" · ");
    const lines = [project.label + " · " + project.id];
    if (!diagnose) {
      const components = await list(c, "get_project", params);
      for (const item of components)
        lines.push(item.name + " · " + item.kinds.join(" / "));
      for (const e of envs)
        lines.push(
          format(e) + " · " + e.packageCount + " 个依赖 · " + time(e.checkedAt),
        );
    } else if (envs.length) {
      const env = await vscode.window.showQuickPick(
        envs.map((e) => ({ label: format(e), description: e.id, id: e.id })),
        { placeHolder: "选择诊断环境" },
      );
      if (!env) return;
      const result = await call(c, "diagnose_dependencies", {
        ...params,
        environmentId: env.id,
      });
      lines.push(env.label + " · " + time(result.checkedAt), result.summary);
      for (const d of result.issues)
        lines.push(
          [d.code, d.parent, d.name, d.installed, d.constraint]
            .filter(Boolean)
            .join(" · "),
        );
      for (const f of result.fixes)
        lines.push("建议复核 " + f.name + " → " + f.version);
      if (result.truncated) lines.push("仅显示前 60 条诊断。");
    }
    if (!envs.length) lines.push("暂无环境索引，请在桌面端重新检查。");
    out.replace(lines.join("\n") + "\n");
    out.show();
  }
  command("projects", () => show(false));
  command("diagnose", () => show(true));
};
