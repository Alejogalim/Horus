import { expect, test } from "vitest";
import { filterCommands, slashQuery } from "./slashCommands";

test("a slash at the start of a line or after a space opens the menu", () => {
  expect(slashQuery("/")).toBe("");
  expect(slashQuery("/hea")).toBe("hea");
  expect(slashQuery("some text /to")).toBe("to");
  expect(slashQuery("/heading 2")).toBe("heading 2");
});

test("ordinary slashes do not open the menu", () => {
  expect(slashQuery("and/or")).toBeNull();
  expect(slashQuery("https://example.com")).toBeNull();
  expect(slashQuery("/ ")).toBeNull();
  expect(slashQuery("/done  ")).toBeNull();
  expect(slashQuery("no slash")).toBeNull();
});

test("commands are found by label or by other words for them", () => {
  expect(filterCommands("todo")[0]?.id).toBe("todo");
  expect(filterCommands("check")[0]?.id).toBe("todo");
  expect(filterCommands("heading 2").map((command) => command.id)).toEqual(["h2"]);
  expect(filterCommands("").length).toBeGreaterThan(10);
  expect(filterCommands("zzz")).toEqual([]);
});

test("table commands are only offered inside a table, and come first there", () => {
  expect(filterCommands("delete")).toEqual([]);
  expect(filterCommands("table").map((command) => command.id)).toEqual(["table"]);
  const inside = filterCommands("", true);
  expect(inside[0]?.id).toBe("row");
  expect(inside.some((command) => command.id === "table")).toBe(false);
  expect(filterCommands("delete", true).map((command) => command.id)).toEqual([
    "delete-row",
    "delete-column",
    "delete-table",
  ]);
});
