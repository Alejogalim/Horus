import js from "@eslint/js";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config(
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["**/*.ts"],
    languageOptions: { globals: globals.node },
    rules: {
      // stdout is the protocol channel between Horus and a connector: one
      // stray console.log corrupts it. Log with console.error.
      "no-console": ["error", { allow: ["error"] }],
    },
  },
  {
    // The check tool is run by a person in a terminal, not by Horus.
    files: ["src/cli.ts", "src/write-schema.ts"],
    rules: { "no-console": "off" },
  },
);
