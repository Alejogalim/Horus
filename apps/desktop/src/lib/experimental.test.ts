import { expect, test } from "vitest";
import { EXPERIMENTAL_OFF_HINT, readableConnectorError } from "./experimental";

test("the backend refusal becomes the line that says where the switch is", () => {
  expect(readableConnectorError("experimental connectors are turned off")).toBe(
    EXPERIMENTAL_OFF_HINT,
  );
  // Any other failure stays as it was.
  expect(readableConnectorError("the Vklass connector is not installed")).toBe(
    "the Vklass connector is not installed",
  );
});

test("the hint sends the owner to the Vault settings", () => {
  expect(EXPERIMENTAL_OFF_HINT).toContain("Vault settings");
});
