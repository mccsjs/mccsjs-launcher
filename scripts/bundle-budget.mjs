import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const DIST = path.resolve("dist");
const MAX_TOTAL = 5 * 1024 * 1024;
const MAX_JS_GZIP = 300 * 1024;

function walk(dir) {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    return entry.isDirectory() ? walk(full) : [full];
  });
}

const files = walk(DIST).map((file) => ({
  file: path.relative(DIST, file),
  raw: fs.statSync(file).size,
}));

const total = files.reduce((sum, item) => sum + item.raw, 0);
const jsFiles = files
  .filter((item) => item.file.endsWith(".js"))
  .map((item) => ({
    ...item,
    gzip: zlib.gzipSync(fs.readFileSync(path.join(DIST, item.file))).length,
  }))
  .sort((a, b) => b.gzip - a.gzip);

console.table(
  jsFiles.slice(0, 5).map((item) => ({
    file: item.file,
    "gzip KB": (item.gzip / 1024).toFixed(1),
  })),
);

let failed = false;
if (total > MAX_TOTAL) {
  console.error(`总体积超限: ${(total / 1024 / 1024).toFixed(2)}MB > 5MB`);
  failed = true;
}
const biggest = jsFiles[0];
if (biggest && biggest.gzip > MAX_JS_GZIP) {
  console.error(`JS 超限: ${(biggest.gzip / 1024).toFixed(0)}KB > 300KB`);
  failed = true;
}
if (failed) process.exit(1);
console.log(`包体达标: 总计 ${(total / 1024).toFixed(0)}KB`);
