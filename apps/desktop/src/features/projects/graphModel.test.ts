import { expect, test } from "vitest";
import type { FileEntry, Page, PageGraph, Project } from "../../lib/ipc";
import {
  buildGraph,
  entryNode,
  entryParts,
  firstMatch,
  folderSlot,
  foldersIn,
  languageLabel,
  languageOf,
  languageSlot,
  matchesLabel,
  noteNode,
  pageSignature,
  PALETTE_SIZE,
  projectNode,
  sameEntries,
  samePageGraph,
  sameProjects,
  tagNode,
  topFolder,
  withinHops,
  type Show,
} from "./graphModel";

const ALL: Show = { files: true, notes: true, tags: true };
const page = (id: string, title: string, projectId: string | null = null): Page => ({
  id,
  title,
  createdAt: 0,
  updatedAt: 0,
  pinned: false,
  projectId,
  deletedAt: null,
  parentId: null,
  private: false,
  icon: null,
  position: id,
  collectionId: null,
});
const project = (id: string, name: string, available = true): Project => ({
  id,
  name,
  path: available ? `/tmp/${id}` : null,
  available,
});
const entry = (name: string, relPath: string, isDir = false): FileEntry => ({ name, relPath, isDir });
const noGraph: PageGraph = { links: [], tags: [] };

test("a project draws its notes and the folder it has open", () => {
  const projects = [project("p1", "Thesis")];
  const pages = [page("a", "Design", "p1"), page("b", "Loose")];
  const open = new Map<string, FileEntry[]>([[projectNode("p1"), [entry("src", "src", true), entry("main.rs", "main.rs")]]]);
  const built = buildGraph(projects, pages, open, noGraph, ALL);

  const ids = built.nodes.map((node) => node.id);
  expect(ids).toContain(projectNode("p1"));
  expect(ids).toContain(entryNode("p1", "src"));
  expect(ids).toContain(noteNode("a"));
  // A page with no project, link or tag is not in the graph.
  expect(ids).not.toContain(noteNode("b"));
  expect(built.edges).toContainEqual([projectNode("p1"), noteNode("a")]);
});

test("notes toggled off leaves the files, and files off leaves the notes", () => {
  const projects = [project("p1", "Thesis")];
  const pages = [page("a", "Design", "p1")];
  const open = new Map<string, FileEntry[]>([[projectNode("p1"), [entry("main.rs", "main.rs")]]]);

  const filesOnly = buildGraph(projects, pages, open, noGraph, { files: true, notes: false, tags: true });
  expect(filesOnly.nodes.map((node) => node.id)).toEqual([projectNode("p1"), entryNode("p1", "main.rs")]);

  const notesOnly = buildGraph(projects, pages, new Map(), noGraph, { files: false, notes: true, tags: true });
  expect(notesOnly.nodes.map((node) => node.id)).toEqual([projectNode("p1"), noteNode("a")]);
});

test("pages joined by a link or a tag are drawn without a project", () => {
  const graph: PageGraph = {
    links: [
      { source: "a", target: "b" },
      { source: "a", target: "gone" },
    ],
    tags: [{ pageId: "c", tag: "method" }],
  };
  const pages = [page("a", "A"), page("b", "B"), page("c", "C"), page("d", "D")];
  const built = buildGraph([], pages, new Map(), graph, ALL);

  const ids = built.nodes.map((node) => node.id);
  expect(ids).toContain(noteNode("a"));
  expect(ids).toContain(noteNode("b"));
  expect(ids).toContain(noteNode("c"));
  expect(ids).not.toContain(noteNode("d"));
  expect(built.edges).toContainEqual([noteNode("a"), noteNode("b"), "link"]);
  expect(built.edges).toContainEqual([noteNode("c"), tagNode("method"), "tag"]);
});

test("a tag is one node with a hash, shared by its pages", () => {
  const graph: PageGraph = {
    links: [],
    tags: [
      { pageId: "a", tag: "method" },
      { pageId: "b", tag: "method" },
    ],
  };
  const built = buildGraph([], [page("a", "A"), page("b", "B")], new Map(), graph, ALL);
  const tags = built.nodes.filter((node) => node.kind === "tag");
  expect(tags).toHaveLength(1);
  expect(tags[0]?.label).toBe("#method");
  expect(built.edges.filter(([, , kind]) => kind === "tag")).toHaveLength(2);
});

test("tags toggled off removes the tag nodes and their edges", () => {
  const graph: PageGraph = { links: [], tags: [{ pageId: "a", tag: "method" }] };
  const built = buildGraph([], [page("a", "A")], new Map(), graph, { files: true, notes: true, tags: false });
  expect(built.nodes.map((node) => node.id)).toEqual([noteNode("a")]);
  expect(built.edges).toHaveLength(0);
});

test("a link to a page that is not drawn makes no dangling edge", () => {
  const graph: PageGraph = { links: [{ source: "a", target: "gone" }], tags: [] };
  const built = buildGraph([], [page("a", "A")], new Map(), graph, ALL);
  expect(built.edges).toHaveLength(0);
});

test("a project whose folder is missing is still drawn, faded", () => {
  const built = buildGraph([project("p1", "Gone", false)], [], new Map(), noGraph, ALL);
  const node = built.nodes[0];
  expect(node?.kind).toBe("project");
  expect(node?.faded).toBe(true);
});

test("a folder with more entries than the cap gets one more node", () => {
  const entries = Array.from({ length: 65 }, (_, index) => entry(`f${index}.rs`, `f${index}.rs`));
  const open = new Map<string, FileEntry[]>([[projectNode("p1"), entries]]);
  const built = buildGraph([project("p1", "Big")], [], open, noGraph, ALL);
  const more = built.nodes.filter((node) => node.kind === "more");
  expect(more).toHaveLength(1);
  expect(more[0]?.label).toBe("+5 more");
  expect(built.nodes.filter((node) => node.kind === "file")).toHaveLength(60);
});

test("search matches labels without case, and finds the first", () => {
  const nodes = [
    { id: "1", label: "Thesis", kind: "project" as const },
    { id: "2", label: "chemistry.md", kind: "file" as const },
    { id: "3", label: "#chem", kind: "tag" as const },
  ];
  expect(matchesLabel("Thesis", "")).toBe(true);
  expect(matchesLabel("Thesis", "  ")).toBe(true);
  expect(matchesLabel("Thesis", "HES")).toBe(true);
  expect(matchesLabel("Thesis", "chem")).toBe(false);
  expect(firstMatch(nodes, "chem")).toBe("2");
  expect(firstMatch(nodes, "#chem")).toBe("3");
  expect(firstMatch(nodes, "")).toBeNull();
  expect(firstMatch(nodes, "nothing")).toBeNull();
});

test("open folders are read back from their node ids", () => {
  const open = new Map<string, FileEntry[]>([
    [projectNode("p1"), []],
    [entryNode("p1", "src"), []],
    [entryNode("p1", "src/deep"), []],
  ]);
  expect(foldersIn(open)).toEqual([
    { nodeId: projectNode("p1"), projectId: "p1", relDir: "" },
    { nodeId: entryNode("p1", "src"), projectId: "p1", relDir: "src" },
    { nodeId: entryNode("p1", "src/deep"), projectId: "p1", relDir: "src/deep" },
  ]);
});

test("an unchanged listing is left alone, so the layout stays settled", () => {
  const listing = [entry("src", "src", true), entry("main.rs", "main.rs")];
  expect(sameEntries(listing, [entry("src", "src", true), entry("main.rs", "main.rs")])).toBe(true);
  expect(sameEntries(listing, [entry("main.rs", "main.rs"), entry("src", "src", true)])).toBe(false);
  expect(sameEntries(listing, [listing[0]!])).toBe(false);
  expect(sameEntries(listing, [entry("src", "src"), entry("main.rs", "main.rs")])).toBe(false);
});

test("an unchanged project list keeps its identity", () => {
  const projects = [project("p1", "One"), project("p2", "Two")];
  expect(sameProjects(projects, [project("p1", "One"), project("p2", "Two")])).toBe(true);
  expect(sameProjects(projects, [project("p1", "One"), project("p2", "Two", false)])).toBe(false);
  expect(sameProjects(projects, [project("p1", "Renamed"), project("p2", "Two")])).toBe(false);
  expect(sameProjects(projects, [project("p2", "Two")])).toBe(false);
});

test("an unchanged page graph keeps its identity", () => {
  const graph: PageGraph = { links: [{ source: "a", target: "b" }], tags: [{ pageId: "a", tag: "x" }] };
  expect(samePageGraph(graph, { links: [{ source: "a", target: "b" }], tags: [{ pageId: "a", tag: "x" }] })).toBe(true);
  // The backend returns links unordered, so the order must not matter.
  expect(
    samePageGraph(
      { links: [{ source: "a", target: "b" }, { source: "b", target: "c" }], tags: graph.tags },
      { links: [{ source: "b", target: "c" }, { source: "a", target: "b" }], tags: graph.tags },
    ),
  ).toBe(true);
  expect(samePageGraph(graph, noGraph)).toBe(false);
  expect(samePageGraph(graph, { links: [{ source: "a", target: "c" }], tags: graph.tags })).toBe(false);
  expect(samePageGraph(graph, { links: graph.links, tags: [{ pageId: "a", tag: "y" }] })).toBe(false);
});

test("the page signature changes with anything the graph shows", () => {
  const first = pageSignature([page("a", "A"), page("b", "B", "p1")]);
  expect(pageSignature([page("a", "A"), page("b", "B", "p1")])).toBe(first);
  expect(pageSignature([page("a", "Renamed"), page("b", "B", "p1")])).not.toBe(first);
  expect(pageSignature([page("a", "A"), page("b", "B")])).not.toBe(first);
  expect(pageSignature([page("a", "A")])).not.toBe(first);
});

test("a file is coloured by the last extension of its label", () => {
  expect(languageOf("main.rs")).toBe("rust");
  expect(languageOf("Component.tsx")).toBe("typescript");
  expect(languageOf("index.MJS")).toBe("javascript");
  expect(languageOf("Cargo.toml")).toBe("config");
  expect(languageOf("notes.md")).toBe("markdown");
  expect(languageOf("run.sh")).toBe("shell");
  expect(languageOf("styles.scss")).toBe("css");
  expect(languageOf("page.svelte")).toBe("markup");
  expect(languageOf("archive.tar.gz")).toBe("other");
  expect(languageOf(".gitignore")).toBe("other");
  expect(languageOf("Makefile")).toBe("other");
  expect(languageOf("trailing.")).toBe("other");
});

test("every language keeps one palette slot and a legend label", () => {
  const keys = [
    "typescript",
    "javascript",
    "rust",
    "python",
    "config",
    "css",
    "markup",
    "markdown",
    "shell",
    "other",
  ] as const;
  const slots = keys.map(languageSlot);
  expect(new Set(slots).size).toBe(keys.length);
  for (const slot of slots) expect(slot).toBeGreaterThanOrEqual(0);
  for (const slot of slots) expect(slot).toBeLessThan(PALETTE_SIZE);
  expect(languageLabel("typescript")).toBe("TypeScript");
  expect(languageLabel("other")).toBe("Other");
});

test("folder colouring uses the top-level folder of the path", () => {
  expect(entryParts(entryNode("p1", "src/deep/main.rs"))).toEqual({ projectId: "p1", relPath: "src/deep/main.rs" });
  expect(entryParts(projectNode("p1"))).toBeNull();
  expect(entryParts("m:p:1")).toBeNull();
  expect(topFolder("src/deep/main.rs")).toBe("src");
  expect(topFolder("main.rs")).toBe("");
  expect(topFolder("/leading")).toBe("");
  // A name always lands in the same palette slot, and in range.
  const slot = folderSlot("src");
  expect(folderSlot("src")).toBe(slot);
  expect(slot).toBeGreaterThanOrEqual(0);
  expect(slot).toBeLessThan(PALETTE_SIZE);
});

test("focus keeps the selected node and its neighbours within N hops", () => {
  const neighbours = new Map<string, Set<string>>([
    ["a", new Set(["b", "c"])],
    ["b", new Set(["a", "d"])],
    ["c", new Set(["a", "d"])],
    ["d", new Set(["b", "c", "e"])],
    ["e", new Set(["d"])],
  ]);
  expect(withinHops(null, neighbours, 2)).toBeNull();
  expect([...withinHops("a", neighbours, 1)!.keys()].sort()).toEqual(["a", "b", "c"]);
  expect([...withinHops("a", neighbours, 2)!.keys()].sort()).toEqual(["a", "b", "c", "d"]);
  expect([...withinHops("a", neighbours, 3)!.keys()].sort()).toEqual(["a", "b", "c", "d", "e"]);
  // A node with no edges still keeps itself visible.
  expect(withinHops("solo", neighbours, 3)).toEqual(new Map([["solo", 0]]));
});

test("plain project data uses the same node ids the Rust graph emits", () => {
  const projects = [project("p1", "Horus")];
  const open = new Map<string, FileEntry[]>([
    [projectNode("p1"), [entry("src", "src", true), entry("README.md", "README.md")]],
    [entryNode("p1", "src"), [entry("main.rs", "src/main.rs")]],
  ]);
  const content = {
    notes: [
      {
        id: "note-1",
        projectId: "p1",
        title: "Auth lives in session.rs",
        markdown: "It rotates tokens.",
        originApp: "Claude Code",
        createdAt: 1,
        updatedAt: 2,
      },
    ],
    tags: [{ target: "file:src/main.rs", tag: "auth", originApp: "Claude Code", createdAt: 1 }],
    links: [
      { id: "l1", source: "note:note-1", target: "file:src/main.rs", originApp: "Claude Code", createdAt: 1 },
    ],
    tours: [
      {
        id: "tour-1",
        projectId: "p1",
        title: "The walk",
        originApp: null,
        createdAt: 1,
        updatedAt: 1,
        steps: [{ position: 0, path: "src/main.rs", note: "Start here.", originApp: null, createdAt: 1 }],
      },
    ],
    pendingTours: [
      {
        id: "draft-1",
        projectId: "p1",
        projectName: "Horus",
        title: "Drafted",
        originApp: "Claude Code",
        createdAt: 1,
        steps: [],
      },
    ],
    activity: [
      {
        id: "a1",
        projectId: "p1",
        appId: "app-1",
        appName: "Claude Code",
        kind: "note",
        target: "n:note-1",
        label: "Auth lives in session.rs",
        at: 1,
      },
    ],
    apps: [],
  };
  const built = buildGraph(
    projects,
    [],
    open,
    noGraph,
    ALL,
    new Map([["p1", content]]),
    new Set(["n:note-1", "f:p1:src/main.rs"]),
  );
  const ids = built.nodes.map((node) => node.id);
  // The same scheme crates/horus-core/src/projects/graph.rs produces.
  expect(ids).toContain("p:p1");
  expect(ids).toContain("n:note-1");
  expect(ids).toContain("t:auth");
  expect(ids).toContain("tr:tour-1");
  expect(ids).toContain("pt:draft-1");
  expect(ids).toContain("f:p1:src/main.rs");
  expect(built.edges).toContainEqual(["n:note-1", "f:p1:src/main.rs", "link"]);
  expect(built.edges).toContainEqual(["f:p1:src/main.rs", "t:auth", "tag"]);
  expect(built.edges).toContainEqual(["p:p1", "tr:tour-1", "tour"]);
  const note = built.nodes.find((node) => node.id === "n:note-1");
  expect(note?.agent).toBe(true);
  expect(built.targets.get("n:note-1")?.kind).toBe("projectNote");
  expect(built.targets.get("tr:tour-1")?.kind).toBe("tour");
});
