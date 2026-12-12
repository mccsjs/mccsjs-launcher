// 由 MC 百科词表生成模组中文名静态表
// 用法：node scripts/gen-wiki-names.mjs [词表路径] [输出路径]
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const source = resolve(process.argv[2] ?? "E:/WikiEntries.txt");
const target = resolve(process.argv[3] ?? resolve(here, "../src/lib/wikiNames.ts"));

const lines = readFileSync(source, "utf8").replace(/^\uFEFF/, "").split(/\r?\n/);
while (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
// 末行是浏览量数据：每位 3 字符、86 进制
const popularityLine = lines.pop();
const alphabet =
  "0123456789" +
  "ABCDEFGHIJKLMNOPQRSTUVWXYZ" +
  "abcdefghijklmnopqrstuvwxyz" +
  [...new Set(popularityLine)]
    .sort()
    .filter((c) => !/[0-9A-Za-z]/.test(c))
    .join("");
const digits = new Map([...alphabet].map((char, index) => [char, index]));
const popularities = [];
for (let i = 0; i < popularityLine.length; i += 3) {
  const value =
    digits.get(popularityLine[i]) * 86 * 86 +
    digits.get(popularityLine[i + 1]) * 86 +
    digits.get(popularityLine[i + 2]);
  popularities.push(value);
}

const curseforge = new Map();
const modrinth = new Map();
const conflicts = { curseforge: 0, modrinth: 0 };

function capitalize(text) {
  return text.length === 0 ? text : text[0].toUpperCase() + text.slice(1);
}

function put(map, kind, key, value) {
  if (!key) return;
  const existing = map.get(key);
  if (existing !== undefined) {
    if (existing[0] !== value[0]) conflicts[kind] += 1;
    return;
  }
  map.set(key, value);
}

let popularityIndex = 0;
for (const line of lines) {
  if (line === "") continue;
  const popularity = popularities[popularityIndex++] ?? 0;
  for (const entry of line.split("¨")) {
    const parts = entry.split("|");
    if (parts.length < 2) continue;
    const slugs = parts[0];
    let name = parts[parts.length - 1].trim();
    if (!name) continue;

    let curseforgeSlug = "";
    let modrinthSlug = "";
    if (slugs.startsWith("@")) {
      modrinthSlug = slugs.replace("@", "");
    } else if (slugs.endsWith("@")) {
      curseforgeSlug = slugs.slice(0, -1);
      modrinthSlug = curseforgeSlug;
    } else if (slugs.includes("@")) {
      const [cf, mr] = slugs.split("@");
      curseforgeSlug = cf;
      modrinthSlug = mr;
    } else {
      curseforgeSlug = slugs;
    }

    if (name.includes("*")) {
      const first = curseforgeSlug || modrinthSlug;
      name = name.replaceAll("*", ` (${capitalize(first.replaceAll("-", " "))})`);
    }

    put(curseforge, "curseforge", curseforgeSlug, [name, popularity]);
    put(modrinth, "modrinth", modrinthSlug, [name, popularity]);
  }
}

// 括号英文可按首字母大写规则从 key 重建时省略，用零宽空格标记
const DERIVED_MARK = "\u200b";

function trimDerivableEnglish(key, name) {
  const match = name.match(/\([^()]*\)\s*$/);
  if (!match) return name;
  const english = match[0].slice(1, -1);
  const normalizedKey = key.toLowerCase().replace(/[^a-z0-9]/g, "");
  const normalizedEnglish = english.toLowerCase().replace(/[^a-z0-9]/g, "");
  if (!normalizedKey || normalizedKey !== normalizedEnglish) return name;
  const fromKey = capitalize(key.replace(/[-_]/g, " ").trim());
  if (english !== fromKey) return name;
  return name.slice(0, match.index).trim() + DERIVED_MARK;
}

function render(map) {
  const body = [...map.entries()]
    .sort(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0))
    .map(([key, [name, popularity]]) => {
      const compact = trimDerivableEnglish(key, name);
      return `  ${JSON.stringify(key)}: [${JSON.stringify(compact)}, ${popularity}],`;
    })
    .join("\n");
  return `{\n${body}\n}`;
}

const output = `// 由 scripts/gen-wiki-names.mjs 生成，勿手改
// 来源：MC 百科词表

export const WIKI_CURSEFORGE_NAMES: Record<string, [string, number]> = ${render(curseforge)};

export const WIKI_MODRINTH_NAMES: Record<string, [string, number]> = ${render(modrinth)};
`;

writeFileSync(target, output, "utf8");

console.log(
  `curseforge=${curseforge.size} modrinth=${modrinth.size} ` +
    `conflicts=${JSON.stringify(conflicts)} bytes=${Buffer.byteLength(output)}`,
);
console.log(`written ${target}`);
