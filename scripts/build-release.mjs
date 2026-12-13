// 构建发布包：打包 + Authenticode + 更新签名
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const args = process.argv.slice(2);
const flag = (name) => args.includes(name);
const option = (name) => {
  const index = args.indexOf(name);
  return index >= 0 ? args[index + 1] : undefined;
};

loadEnv(join(root, ".env"));

// Node 26 不能 spawn .cmd，直接跑 JS 入口
const tauriEntry = join(root, "node_modules", "@tauri-apps", "cli", "tauri.js");

function loadEnv(file) {
  if (!existsSync(file)) return;
  for (const line of readFileSync(file, "utf8").split(/\r?\n/)) {
    const match = line.match(/^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*)\s*$/);
    if (!match) continue;
    const key = match[1];
    if (process.env[key] !== undefined) continue;
    process.env[key] = match[2].replace(/^["']|["']$/g, "");
  }
}

function run(command, commandArgs, options = {}) {
  const result = spawnSync(command, commandArgs, {
    cwd: root,
    stdio: "inherit",
    ...options,
  });
  if (result.error) throw result.error;
  return result.status ?? 1;
}

function findInstaller() {
  const dir = join(root, "src-tauri", "target", "release", "bundle", "nsis");
  if (!existsSync(dir)) return undefined;
  const files = readdirSync(dir)
    .filter((name) => name.endsWith("-setup.exe"))
    .map((name) => join(dir, name))
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  return files[0];
}

const explicit = option("--file");
if (flag("--skip-build")) {
  console.log("跳过打包");
} else {
  console.log("== 打包 ==");
  const buildArgs = ["build"];
  const signingConfig = join(root, "src-tauri", "tauri.signing.json");
  if (existsSync(signingConfig)) {
    buildArgs.push("--config", signingConfig);
  }
  const status = run(process.execPath, [tauriEntry, ...buildArgs], {
    env: { ...process.env, MCL_BUILD_CHANNEL: "release" },
  });
  if (status !== 0) process.exit(status);
}

const installer = explicit ? resolve(explicit) : findInstaller();
if (!installer || !existsSync(installer)) {
  console.error("找不到安装包");
  process.exit(1);
}
console.log(`安装包：${installer}`);

let failed = false;

if (!flag("--no-authenticode")) {
  const script = join(root, "scripts", "self-sign.ps1");
  if (!existsSync(script)) {
    console.warn("缺少 scripts/self-sign.ps1，跳过 Authenticode");
  } else {
    console.log("== Authenticode ==");
    const status = run("powershell", [
      "-NoProfile",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      script,
      installer,
    ]);
    if (status !== 0) {
      console.error("Authenticode 签名失败");
      failed = true;
    } else {
      run("powershell", [
        "-NoProfile",
        "-Command",
        `(Get-AuthenticodeSignature '${installer.replaceAll("'", "''")}').Status`,
      ]);
    }
  }
}

if (!flag("--no-minisign")) {
  const keyPath =
    process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ??
    "C:\\Users\\mccsjs\\.tauri\\mcl-updater.key";
  const password = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD?.trim();
  if (!existsSync(keyPath)) {
    console.warn(`缺少私钥 ${keyPath}，跳过更新签名`);
  } else {
    console.log("== 更新签名 ==");
    const signArgs = [tauriEntry, "signer", "sign", "-f", keyPath];
    if (password) signArgs.push("-p", password);
    signArgs.push(installer);
    const status = run(process.execPath, signArgs);
    if (status !== 0) {
      console.error("更新签名失败");
      failed = true;
    } else {
      const sigFile = `${installer}.sig`;
      if (existsSync(sigFile)) {
        console.log("== 清单 signature 字段 ==");
        console.log(JSON.stringify(readFileSync(sigFile, "utf8").trim()));
      }
    }
  }
}

process.exit(failed ? 1 : 0);
