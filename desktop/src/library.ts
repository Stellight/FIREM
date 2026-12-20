export type Card = {
  id: string;
  project: string;
  tags: string[];
  favorite: boolean;
  sleeping: boolean;
  count: number;
  kinds: string[];
  search: string;
};
export type Index = { workspace: string; projects: Card[] };

export function prepareIndex(index: Index) {
  const root =
    index.workspace.split(/[\\/]/).filter(Boolean).pop() || index.workspace;
  for (const p of index.projects) {
    p.search = [
      p.project === "." ? root : p.project,
      ...p.tags,
      ...p.kinds,
      p.search,
    ]
      .join("\n")
      .toLowerCase();
  }
  return index;
}

// Count all matches, but retain only the requested page and a fallback for removals.
export function selectPage(
  projects: Card[],
  needle: string,
  tag: string,
  favorites: boolean,
  offset: number,
) {
  const first: Card[] = [];
  const page: Card[] = [];
  let total = 0,
    components = 0;
  for (const p of projects) {
    if (favorites && !p.favorite) break;
    if (tag && !p.tags.includes(tag)) continue;
    if (needle && !p.search.includes(needle)) continue;
    if (total < 60) first.push(p);
    else if (total >= offset && page.length < 60) page.push(p);
    total++;
    components += p.count;
  }
  return { items: offset && page.length ? page : first, total, components };
}
