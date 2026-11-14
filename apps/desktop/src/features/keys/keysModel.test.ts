import { describe, expect, it } from "vitest";

import type { KeyItem } from "../../lib/ipc";
import {
  breachText,
  draftForKind,
  draftFromKey,
  emptyDraft,
  keySubtitle,
  KEY_KINDS,
  kindLabel,
  strength,
  trashDaysLeft,
} from "./keysModel";

const key: KeyItem = {
  id: "k1",
  name: "OpenAI",
  kind: "api_key",
  username: null,
  url: "https://api.openai.com",
  notes: "rotate",
  usedBy: "Calendar",
  createdAt: 1,
  updatedAt: 2,
  deletedAt: null,
  breachCount: null,
  breachCheckedAt: null,
};

describe("keys model", () => {
  it("has the three kinds and the fields the decision gives each", () => {
    expect(KEY_KINDS.map((info) => info.kind)).toEqual(["password", "api_key", "note"]);
    const password = KEY_KINDS.find((info) => info.kind === "password")!;
    expect([password.username, password.url, password.notes]).toEqual([true, true, false]);
    const api = KEY_KINDS.find((info) => info.kind === "api_key")!;
    expect([api.username, api.url, api.notes]).toEqual([false, true, true]);
    const note = KEY_KINDS.find((info) => info.kind === "note")!;
    expect([note.username, note.url, note.notes, note.secretMultiline]).toEqual([
      false,
      false,
      false,
      true,
    ]);
    expect(kindLabel("api_key")).toBe("API key");
    expect(kindLabel("unknown")).toBe("Key");
  });

  it("drops fields a kind does not use", () => {
    const draft = { ...emptyDraft("password"), name: "  ", username: "me", url: "u", notes: "n" };
    expect(draftForKind(draft, "note")).toEqual({
      name: "",
      kind: "note",
      username: null,
      url: null,
      notes: null,
      usedBy: null,
    });
    expect(draftForKind(draft, "api_key")).toMatchObject({
      username: null,
      url: "u",
      notes: "n",
    });
  });

  it("round-trips a key into the form and back", () => {
    expect(draftFromKey(key)).toEqual({
      name: "OpenAI",
      kind: "api_key",
      username: null,
      url: "https://api.openai.com",
      notes: "rotate",
      usedBy: "Calendar",
    });
  });

  it("rates length and classes without promising anything", () => {
    expect(strength("").label).toBe("Empty");
    expect(strength("abc").score).toBeLessThan(strength("abcDEF123!").score);
    expect(strength("abcDEF123!@#$%^&*more").score).toBe(4);
    expect(strength("abcDEF123!@#$%^&*more").label).toBe("Strong");
  });

  it("describes the trash and a leak count", () => {
    const now = 30 * 24 * 60 * 60 * 1000;
    expect(trashDaysLeft(now - 1 * 24 * 60 * 60 * 1000, now)).toBe("29 days left");
    expect(trashDaysLeft(now - 30 * 24 * 60 * 60 * 1000, now)).toBe("last day");
    expect(breachText(0)).toBe("No known leaks for this secret.");
    expect(breachText(2)).toBe("Found in 2 known breaches.");
    expect(breachText(1)).toBe("Found in 1 known breach.");
  });

  it("uses the username, then the note label, as the sidebar line", () => {
    expect(keySubtitle(key)).toBe("https://api.openai.com");
    expect(keySubtitle({ ...key, username: "me" })).toBe("me");
    expect(keySubtitle({ ...key, kind: "note", url: null })).toBe("Secure note");
  });
});
