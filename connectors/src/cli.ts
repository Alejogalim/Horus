/**
 * pnpm check <name>              checks src/<name>/index.ts
 * pnpm check --cmd <program...>  checks a connector written in any language
 *
 * Field values come from .secrets/<name>.json (never committed):
 *   { "settings": { ... }, "secrets": { ... } }
 * With --cmd, pass the file with --config <path>.
 */
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { checkConnector, type CheckOptions } from "./check.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const argv = process.argv.slice(2);

function usage(): never {
  console.error("Usage: pnpm check <name> [--from YYYY-MM-DD] [--to YYYY-MM-DD]");
  console.error("       pnpm check [--config file.json] --cmd <program> [args...]");
  process.exit(2);
}

function takeFlag(name: string): string | undefined {
  const cmdAt = argv.indexOf("--cmd");
  const at = argv.indexOf(name);
  if (at === -1 || (cmdAt !== -1 && at > cmdAt)) return undefined;
  const [, value] = argv.splice(at, 2);
  return value ?? usage();
}

function day(offset: number): string {
  return new Date(Date.now() + offset * 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
}

const from = takeFlag("--from") ?? day(-7);
const to = takeFlag("--to") ?? day(30);
let configPath = takeFlag("--config");

let command: string;
let args: string[];
const cmdAt = argv.indexOf("--cmd");
if (cmdAt !== -1) {
  const [program, ...rest] = argv.slice(cmdAt + 1);
  if (!program) usage();
  command = program;
  args = rest;
} else {
  const name = argv[0];
  if (!name) usage();
  const entry = join(root, "src", name, "index.ts");
  if (!existsSync(entry)) {
    console.error(`No connector at ${entry}`);
    process.exit(2);
  }
  command = process.execPath;
  args = [entry];
  configPath ??= join(root, ".secrets", `${name}.json`);
}

let config: Pick<CheckOptions, "settings" | "secrets"> = {};
if (configPath && existsSync(configPath)) {
  config = JSON.parse(readFileSync(configPath, "utf8")) as typeof config;
}

const report = await checkConnector({ command, args, from, to, ...config });

for (const step of report.steps) {
  console.log(`${step.ok ? "ok  " : "FAIL"}  ${step.name}${step.detail ? `  —  ${step.detail}` : ""}`);
}
if (report.events.length > 0) {
  console.log("\nFirst events:");
  for (const event of report.events.slice(0, 8)) {
    console.log(`  ${event.start.padEnd(25)}  ${event.kind.padEnd(8)}  ${event.title}`);
  }
}
console.log(report.ok ? "\nThis connector follows the contract." : "\nNot ready yet: fix the FAIL line above.");
process.exit(report.ok ? 0 : 1);
