import type { ContentKind } from "./types";

export const CONTENT_KIND_LABELS: Record<ContentKind, string> = {
  vanilla: "原版游戏",
  mods: "模组",
  modpacks: "整合包",
  resourcepacks: "资源包",
  shaderpacks: "光影包",
  schematics: "建筑图纸",
  datapacks: "数据包",
  worlds: "地图",
  servers: "服务器",
};
