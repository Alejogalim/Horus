import { expect, test } from "vitest";
import { extensionOf, fileKind, isImagePath, languageFor, recentFiles } from "./files";

test("extensions, including names with no dot", () => {
  expect(extensionOf("src/app/main.tsx")).toBe("tsx");
  expect(extensionOf("README")).toBe("");
  expect(extensionOf(".env")).toBe("");
  expect(extensionOf("a/b/.gitignore")).toBe("");
  expect(extensionOf("Makefile")).toBe("");
});

test("only the four picture types are read as images", () => {
  expect(isImagePath("a/b/photo.png")).toBe(true);
  expect(isImagePath("icon.JPG")).toBe(true);
  expect(isImagePath("drawing.webp")).toBe(true);
  expect(isImagePath("logo.svg")).toBe(false);
  expect(isImagePath("notes.md")).toBe(false);
});

test("about ten languages map to a highlighter name", () => {
  expect(languageFor("main.rs")).toBe("rust");
  expect(languageFor("app.tsx")).toBe("typescript");
  expect(languageFor("Cargo.toml")).toBe("ini");
  expect(languageFor("page.html")).toBe("xml");
  expect(languageFor("README.md")).toBe("markdown");
  expect(languageFor("run.sh")).toBe("bash");
  expect(languageFor("data.unknownext")).toBe(null);
  expect(languageFor("LICENSE")).toBe(null);
});

test("file kinds group for the tree icon", () => {
  expect(fileKind("a.png")).toBe("image");
  expect(fileKind("a.json")).toBe("data");
  expect(fileKind("a.md")).toBe("doc");
  expect(fileKind("a.rs")).toBe("code");
  expect(fileKind("LICENSE")).toBe("other");
});

test("recent files are the newest first, undated last, capped", () => {
  const files = [
    { path: "old.ts", size: 1, modifiedAt: 100 },
    { path: "none.ts", size: 1, modifiedAt: null },
    { path: "new.ts", size: 1, modifiedAt: 900 },
    { path: "mid.ts", size: 1, modifiedAt: 500 },
  ];
  expect(recentFiles(files, 3).map((file) => file.path)).toEqual(["new.ts", "mid.ts", "old.ts"]);
  expect(recentFiles(files).map((file) => file.path).at(-1)).toBe("none.ts");
});
