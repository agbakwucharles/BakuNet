// Prints the licenses of everything that ships in the app, for the release page.
//   node scripts/licenses.mjs > THIRD_PARTY_LICENSES.txt
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

const texts = (dir) => readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice)/i.test(f) && !f.endsWith(".rs")).flatMap((f) => { try { return [readFileSync(join(dir, f), "utf8").trim()]; } catch { return []; } });
const entries = [];

const meta = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--locked"], { maxBuffer: 1 << 28 }));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const shipped = new Set();
const queue = [...meta.workspace_members];
while (queue.length) {
  const id = queue.pop();
  if (shipped.has(id)) continue;
  shipped.add(id);
  // `kind: null` is a normal dependency. Build and test tools are not part of the app.
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) queue.push(d.pkg);
}
for (const p of meta.packages) if (shipped.has(p.id) && p.source) entries.push({ name: `${p.name} ${p.version}`, license: p.license ?? "see text", texts: texts(dirname(p.manifest_path)) });

const seen = new Set();
const visit = (name, from) => {
  let dir = from;
  while (!existsSync(join(dir, "node_modules", name, "package.json"))) {
    const up = dirname(dir);
    if (up === dir) return;
    dir = up;
  }
  const path = join(dir, "node_modules", name);
  if (seen.has(path)) return;
  seen.add(path);
  const p = JSON.parse(readFileSync(join(path, "package.json"), "utf8"));
  entries.push({ name: `${p.name} ${p.version}`, license: typeof p.license === "string" ? p.license : "see text", texts: texts(path) });
  for (const d of Object.keys(p.dependencies ?? {})) visit(d, path);
};
for (const d of Object.keys(JSON.parse(readFileSync("package.json", "utf8")).dependencies)) visit(d, process.cwd());

entries.push({ name: "MAC vendor table (IEEE registry, from the oui-data package)", license: "BSD-2-Clause", texts: [readFileSync("crates/netcore/data/LICENSE", "utf8").trim()] });
entries.sort((a, b) => a.name.localeCompare(b.name));
console.log(`BakuNet includes the following ${entries.length} components.\n`);
for (const e of entries) console.log(`${"=".repeat(78)}\n${e.name}\nLicense: ${e.license}\n\n${e.texts.join("\n\n") || "(The package has no license file. Its license is named above.)"}\n`);
