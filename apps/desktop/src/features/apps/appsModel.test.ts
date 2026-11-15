import { describe, expect, it } from "vitest";
import {
  DEFAULT_SCOPES,
  KNOWN_SCOPES,
  canPair,
  isRefusal,
  mcpCommand,
  parseTagList,
  resultLabel,
  scopeLabel,
  shellQuote,
  toggleSection,
  unique,
} from "./appsModel";

describe("appsModel", () => {
  it("offers Life read first and defaults to the three read scopes", () => {
    expect(KNOWN_SCOPES[0]?.id).toBe("life:read");
    expect(DEFAULT_SCOPES).toEqual(["life:read", "calendar:read", "mail:read"]);
    expect(scopeLabel("life:read")).toBe("Read Life");
    expect(scopeLabel("calendar:read")).toBe("Read calendar");
    expect(scopeLabel("mail:read")).toBe("Read mail");
    expect(scopeLabel("unknown:scope")).toBe("unknown:scope");
  });

  it("describes calendar and mail without promising links or attachments", () => {
    const hint = (id: string) => KNOWN_SCOPES.find((scope) => scope.id === id)?.hint ?? "";
    expect(hint("calendar:read")).toMatch(/never/i);
    expect(hint("mail:read")).toMatch(/never/i);
    expect(hint("mail:read")).toMatch(/attachment/i);
  });

  it("parses a tag list the way the backend normalises it", () => {
    expect(parseTagList("#Chemistry, ib-2026\n maths ,, ")).toEqual([
      "chemistry",
      "ib-2026",
      "maths",
    ]);
    expect(parseTagList("")).toEqual([]);
  });

  it("toggles a scope and keeps the offered order", () => {
    expect(toggleSection([], "semantic:read")).toEqual(["semantic:read"]);
    const both = toggleSection(["life:read"], "semantic:read");
    expect(both).toEqual(["life:read", "semantic:read"]);
    expect(toggleSection(both, "life:read")).toEqual(["semantic:read"]);
  });

  it("cannot pair without a name and at least one scope", () => {
    expect(canPair("", DEFAULT_SCOPES)).toBe(false);
    expect(canPair("   ", DEFAULT_SCOPES)).toBe(false);
    expect(canPair("Claude", [])).toBe(false);
    expect(canPair("Claude", DEFAULT_SCOPES)).toBe(true);
  });

  it("builds the exact claude mcp add line", () => {
    expect(mcpCommand("/usr/bin/horus-mcp", "horus_abc")).toBe(
      "claude mcp add horus -- /usr/bin/horus-mcp --token horus_abc",
    );
  });

  it("quotes only words a shell would otherwise split", () => {
    expect(shellQuote("horus_abc")).toBe("horus_abc");
    expect(shellQuote("/path/with space/horus-mcp")).toBe("'/path/with space/horus-mcp'");
    expect(shellQuote("it's")).toBe("'it'\\''s'");
  });

  it("describes a result code in words the owner reads", () => {
    expect(resultLabel("ok")).toBe("Read");
    expect(resultLabel("forbidden")).toBe("Refused by scope");
    expect(resultLabel("locked")).toMatch(/locked/);
    expect(isRefusal("ok")).toBe(false);
    expect(isRefusal("not_found")).toBe(false);
    expect(isRefusal("forbidden")).toBe(true);
    expect(isRefusal("locked")).toBe(true);
  });

  it("removes duplicates while keeping order", () => {
    expect(unique(["b", "a", "b"])).toEqual(["b", "a"]);
  });
});
