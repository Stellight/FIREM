import assert from "node:assert/strict";
import { test } from "node:test";
import { prepareIndex, selectPage } from "./src/library.ts";

const { projects } = prepareIndex({
  workspace: "D:\\Workspace\\测试Repo",
  projects: Array.from({ length: 123 }, (_, i) => ({
    id: String(i),
    project: i ? "pkg-" + i : ".",
    tags: i % 2 ? ["Tools"] : [],
    favorite: i < 13,
    sleeping: false,
    count: 2,
    kinds: ["Python"],
    search: i ? "backend/" + i + "\nrun.py\n" : "package.json\n",
  })),
});

test("search includes root name, tags, ecosystem, member directories and files", () => {
  for (const [query, total] of [
    ["测试repo", 1],
    ["tools", 61],
    ["python", 123],
    ["backend/122", 1],
    ["run.py", 122],
    ["missing", 0],
  ]) {
    assert.equal(selectPage(projects, query, "", false, 0).total, total);
  }
  const filtered = selectPage(projects, "py", "Tools", true, 0);
  assert.equal(filtered.total, 6);
  assert.equal(filtered.components, 12);
});

test("pages retain order and counts and recover after last page removal", () => {
  const pages = [0, 60, 120].map((n) => selectPage(projects, "", "", false, n));
  assert.deepEqual(
    pages.map((p) => p.items.length),
    [60, 60, 3],
  );
  assert.deepEqual(
    pages.flatMap((p) => p.items),
    projects,
  );
  assert.equal(pages[2].components, 246);
  const shorter = selectPage(projects.slice(0, 120), "", "", false, 120);
  assert.deepEqual(shorter.items, pages[0].items);
});
