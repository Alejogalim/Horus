import { describe, expect, it } from "vitest";
import type { Page } from "../../lib/ipc";
import { filingTargets } from "./inboxModel";

function page(id: string, parentId: string | null = null, title = id): Page {
  return {
    id,
    title,
    createdAt: 0,
    updatedAt: 0,
    pinned: false,
    projectId: null,
    deletedAt: null,
    parentId,
    private: false,
    icon: null,
    position: id,
    collectionId: null,
  };
}

describe("filingTargets", () => {
  it("offers every ordinary page, without the Inbox or the note itself", () => {
    const pages = [page("inbox"), page("note", "inbox"), page("school"), page("chem", "school")];
    const targets = filingTargets(pages, "inbox", "note").map((candidate) => candidate.id);
    expect(targets).toEqual(["school", "chem"]);
  });

  it("leaves out everything inside the note", () => {
    const pages = [page("inbox"), page("note", "inbox"), page("child", "note"), page("other")];
    const targets = filingTargets(pages, "inbox", "note").map((candidate) => candidate.id);
    expect(targets).toEqual(["other"]);
  });

  it("still offers the top level when no other page exists", () => {
    const pages = [page("inbox"), page("note", "inbox")];
    expect(filingTargets(pages, "inbox", "note")).toEqual([]);
  });
});
