/** Regenerates contract.schema.json from contract.ts. Run with `pnpm schema`. */
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { contractJsonSchema } from "./contract.ts";

const target = fileURLToPath(new URL("../contract.schema.json", import.meta.url));
writeFileSync(target, `${JSON.stringify(contractJsonSchema(), null, 2)}\n`);
console.log(`Wrote ${target}`);
