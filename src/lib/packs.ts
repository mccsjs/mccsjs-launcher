import { open as openFileDialog, save as saveFileDialog } from "@tauri-apps/plugin-dialog";

import type { PackFormat } from "./types";

export type PackImportSource =
  | { kind: "file"; value: string }
  | { kind: "url"; value: string };

export const PACK_FORMATS: Array<{
  id: PackFormat;
  label: string;
  extension: string;
  note: string;
}> = [
  {
    id: "mrpack",
    label: "Modrinth",
    extension: "mrpack",
    note: "Modrinth 模组按下载链接列出，其余内容包含在文件中。",
  },
  {
    id: "curseforge",
    label: "CurseForge",
    extension: "zip",
    note: "CurseForge 模组按项目列出，其余内容包含在文件中。",
  },
];

export async function pickPackFile(): Promise<string | null> {
  const chosen = await openFileDialog({
    multiple: false,
    directory: false,
    title: "选择整合包文件",
    filters: [{ name: "Modpack", extensions: ["mrpack", "zip", "toml"] }],
  });
  return typeof chosen === "string" ? chosen : null;
}

export async function pickPackwizFile(): Promise<string | null> {
  const chosen = await openFileDialog({
    multiple: false,
    directory: false,
    title: "选择 pack.toml",
    filters: [{ name: "packwiz pack", extensions: ["toml"] }],
  });
  return typeof chosen === "string" ? chosen : null;
}

export async function pickBannerFile(mode: "banner" | "logo"): Promise<string | null> {
  const extensions =
    mode === "logo"
      ? ["png", "jpg", "jpeg", "webp", "gif"]
      : ["png", "jpg", "jpeg", "webp", "gif", "mp4", "webm", "mkv", "mov"];
  const chosen = await openFileDialog({
    multiple: false,
    directory: false,
    title: mode === "logo" ? "选择图标" : "选择横幅",
    filters: [{ name: mode === "logo" ? "Images" : "图片和视频", extensions }],
  });
  return typeof chosen === "string" ? chosen : null;
}

export async function pickPackDestination(
  suggested: string,
  format: PackFormat,
): Promise<string | null> {
  const extension = PACK_FORMATS.find((entry) => entry.id === format)?.extension ?? "zip";
  const chosen = await saveFileDialog({
    title: "导出整合包",
    defaultPath: suggested,
    filters: [{ name: "Modpack", extensions: [extension] }],
  });
  return typeof chosen === "string" ? chosen : null;
}
