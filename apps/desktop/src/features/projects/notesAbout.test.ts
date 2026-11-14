import { describe, expect, it } from "vitest";
import type { ProjectContent } from "../../lib/ipc";
import { notesAbout } from "./notesAbout";

const note = (id: string, updatedAt: number) => ({
  id,
  projectId: "p",
  title: id,
  markdown: id,
  originApp: null,
  createdAt: updatedAt,
  updatedAt,
});

const content = {
  notes: [note("a", 1), note("b", 3), note("c", 2)],
  links: [
    { id: "1", source: "note:a", target: "folder:src", originApp: null, createdAt: 1 },
    { id: "2", source: "note:b", target: "folder:src", originApp: null, createdAt: 3 },
    { id: "3", source: "note:c", target: "file:src/main.rs", originApp: null, createdAt: 2 },
    { id: "4", source: "file:x", target: "folder:src", originApp: null, createdAt: 2 },
  ],
} as unknown as ProjectContent;

describe("notesAbout", () => {
  it("lists the notes linked to a folder, newest first", () => {
    expect(notesAbout(content, "folder:src").map((n) => n.id)).toEqual(["b", "a"]);
  });
  it("tells a folder from a file", () => {
    expect(notesAbout(content, "file:src/main.rs").map((n) => n.id)).toEqual(["c"]);
    expect(notesAbout(content, "file:src")).toEqual([]);
  });
  it("is empty without content", () => {
    expect(notesAbout(undefined, "folder:src")).toEqual([]);
  });
});
