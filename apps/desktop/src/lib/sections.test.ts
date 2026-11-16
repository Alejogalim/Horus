import { expect, test } from "vitest";
import { sectionVisible } from "./sections";

test("only the Connector section needs the Experimental connectors switch", () => {
  const alwaysOn = [
    "life",
    "projects",
    "collections",
    "keys",
    "documents",
    "organizer",
    "mail",
  ] as const;
  for (const section of alwaysOn) {
    expect(sectionVisible(section, false)).toBe(true);
    expect(sectionVisible(section, true)).toBe(true);
  }
  expect(sectionVisible("connector", false)).toBe(false);
  expect(sectionVisible("connector", true)).toBe(true);
});
