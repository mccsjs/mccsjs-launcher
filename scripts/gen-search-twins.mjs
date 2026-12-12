// 生成跨源身份表
// 用法：node scripts/gen-search-twins.mjs [词表] [输出]
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const source = resolve(process.argv[2] ?? "E:/WikiEntries.txt");
const target = resolve(
  process.argv[3] ?? resolve(here, "../src-tauri/src/search/data/twins.tsv"),
);

const lines = readFileSync(source, "utf8").replace(/^\uFEFF/, "").split(/\r?\n/);
while (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
lines.pop();

const pairs = new Map();

for (const line of lines) {
  if (!line) continue;
  for (const entry of line.split("¨")) {
    const slugs = entry.split("|")[0];
    let curseforge = "";
    let modrinth = "";
    if (slugs.startsWith("@")) {
      modrinth = slugs.slice(1);
    } else if (slugs.endsWith("@")) {
      curseforge = slugs.slice(0, -1);
      modrinth = curseforge;
    } else if (slugs.includes("@")) {
      [curseforge, modrinth] = slugs.split("@");
    } else {
      curseforge = slugs;
    }
    curseforge = curseforge.trim().toLowerCase();
    modrinth = modrinth.trim().toLowerCase();
    if (!curseforge || !modrinth) continue;
    pairs.set(`${curseforge}\t${modrinth}`, [curseforge, modrinth]);
  }
}

const sorted = [...pairs.values()].sort(
  ([left], [right]) => (left < right ? -1 : left > right ? 1 : 0),
);
writeFileSync(target, sorted.map(([cf, mr]) => `${cf}\t${mr}`).join("\n") + "\n", "utf8");
console.log(`twins=${sorted.length} written ${target}`);
