// Rebuilds the MAC vendor table from the oui-data package, which mirrors the IEEE registry.
//
//   npm pack oui-data && tar xzf oui-data-*.tgz && node scripts/update-oui.mjs package/index.json
import { readFileSync, writeFileSync } from "node:fs";

const source = process.argv[2];
if (!source) {
  console.error("usage: node scripts/update-oui.mjs path/to/oui-data/index.json");
  process.exit(1);
}
const target = new URL("../crates/netcore/data/oui.tsv", import.meta.url);
const rows = Object.entries(JSON.parse(readFileSync(source, "utf8")))
  .map(([prefix, text]) => [prefix.toUpperCase(), text.split("\n")[0].replaceAll(/\s+/g, " ").trim()])
  .filter(([prefix, name]) => /^[0-9A-F]{6,9}$/.test(prefix) && name && name !== "Private")
  // The lookup is a binary search over bytes, so this must not be a locale-aware sort.
  .sort(([a], [b]) => (a < b ? -1 : 1));
if (rows.length < 30_000) throw new Error(`Only ${rows.length} rows. The source format may have changed.`);
writeFileSync(target, rows.map((r) => `${r.join("\t")}\n`).join(""));
console.log(`${rows.length} prefixes written`);
