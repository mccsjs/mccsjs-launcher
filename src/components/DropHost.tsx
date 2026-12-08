import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Loader2, PackageOpen } from "lucide-react";
import { toast } from "sonner";

import { api } from "../lib/api";
import type { DroppedPath, LauncherKind, LauncherSource } from "../lib/types";
import { useStore } from "../store";
import { ImportPackModal } from "./ImportPackModal";
import { ImportInstanceModal } from "./ImportInstanceModal";
import { InstancePickerModal } from "./InstancePickerModal";
import { ContentKindPickerModal } from "./ContentKindPickerModal";
import { NestedArchiveConfirmModal } from "./NestedArchiveConfirmModal";
import {
  ModCompatConfirmModal,
  type IncompatibleMod,
} from "./ModCompatConfirmModal";
import { MigrateModal } from "./MigrateModal";
import { WorldPickerModal } from "./WorldPickerModal";

const MEDIA_EXTENSIONS = new Set([
  "png",
  "jpg",
  "jpeg",
  "webp",
  "gif",
  "bmp",
  "ico",
  "svg",
  "mp4",
  "webm",
  "mkv",
  "mov",
  "avi",
]);

function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

function isMedia(path: string): boolean {
  const extension = path.split(".").pop()?.toLowerCase() ?? "";
  return MEDIA_EXTENSIONS.has(extension);
}

export function DropHost() {
  const view = useStore((s) => s.view);
  const selectedInstanceId = useStore((s) => s.selectedInstanceId);
  const [hover, setHover] = useState<string[]>([]);
  const [reading, setReading] = useState(false);
  const [current, setCurrent] = useState<DroppedPath | null>(null);
  const [pickerItems, setPickerItems] = useState<DroppedPath[] | null>(null);
  const [worldPick, setWorldPick] = useState<{
    instanceId: string;
    items: DroppedPath[];
  } | null>(null);
  const [kindPick, setKindPick] = useState<{
    target: string;
    items: DroppedPath[];
    index: number;
  } | null>(null);
  const [nestedConfirm, setNestedConfirm] = useState<DroppedPath | null>(null);
  const [compatPick, setCompatPick] = useState<{
    target: string;
    items: DroppedPath[];
    incompatible: IncompatibleMod[];
  } | null>(null);

  const queue = useRef<DroppedPath[]>([]);
  const pendingContent = useRef<DroppedPath[]>([]);
  const tempPath = useRef<string | null>(null);
  const openRef = useRef(false);
  const resolving = useRef(false);
  const context = useRef({ view, selectedInstanceId });

  useEffect(() => {
    context.current = { view, selectedInstanceId };
  }, [view, selectedInstanceId]);

  const installDatapacks = useCallback(
    async (target: string, world: string, items: DroppedPath[]) => {
      let installed = 0;
      const failures: string[] = [];
      for (const item of items) {
        try {
          if (item.content_folder) {
            await api.installDropFolderContent(target, "datapacks", item.path, world);
          } else {
            await api.addDatapacks(target, world, [item.path]);
          }
          installed += 1;
        } catch (cause) {
          failures.push(`${item.name}：${String(cause)}`);
        }
      }
      if (installed > 0) {
        useStore.getState().bumpDropEpoch();
        toast.success(`已安装 ${installed} 个数据包到 ${world}`);
      }
      if (failures.length > 0) {
        toast.error(failures.join("\n"));
      }
    },
    [],
  );

  const routeDatapacks = useCallback(
    async (target: string, items: DroppedPath[]) => {
      try {
        const worlds = await api.listInstanceWorlds(target);
        if (worlds.length === 0) {
          toast.error("这个实例还没有世界，无法安装数据包。");
          return;
        }
        if (worlds.length === 1) {
          await installDatapacks(target, worlds[0].folder_name, items);
          return;
        }
        setWorldPick({ instanceId: target, items });
      } catch (cause) {
        toast.error(String(cause));
      }
    },
    [installDatapacks],
  );

  const installResolved = useCallback(
    async (target: string, items: DroppedPath[]) => {
      let installed = 0;
      const failures: string[] = [];
      for (const item of items) {
        if (item.content_kind === "datapacks") continue;
        try {
          if (item.content_kind === "worlds") {
            const inspection = await api.inspectWorldSource(item.path);
            const ids = inspection.candidates.map((candidate) => candidate.id);
            if (ids.length === 0) {
              throw new Error("没有可导入的世界");
            }
            await api.importWorlds(target, item.path, ids);
          } else if (item.content_kind && item.content_folder) {
            await api.installDropFolderContent(target, item.content_kind, item.path);
          } else if (item.content_kind) {
            await api.addInstanceContent(target, item.content_kind, [item.path]);
          } else {
            continue;
          }
          installed += 1;
        } catch (cause) {
          failures.push(`${item.name}：${String(cause)}`);
        }
      }
      if (installed > 0) {
        useStore.getState().bumpDropEpoch();
        toast.success(`已安装 ${installed} 项内容`);
      }
      if (failures.length > 0) {
        toast.error(failures.join("\n"));
      }
      const datapacks = items.filter((item) => item.content_kind === "datapacks");
      if (datapacks.length > 0) {
        await routeDatapacks(target, datapacks);
      }
    },
    [routeDatapacks],
  );

  const installContent = useCallback(
    async (target: string, items: DroppedPath[]) => {
      const index = items.findIndex((item) => item.content_candidates.length > 1);
      if (index >= 0) {
        setKindPick({ target, items, index });
        return;
      }

      const mods = items.filter(
        (item) => item.content_kind === "mods" && !item.content_folder,
      );
      if (mods.length > 0) {
        const incompatible: IncompatibleMod[] = [];
        for (const mod of mods) {
          try {
            const result = await api.checkModCompatibility(target, mod.path);
            if (!result.compatible && result.reason) {
              incompatible.push({ name: mod.name, reason: result.reason });
            }
          } catch {
            /* 检查失败不拦安装 */
          }
        }
        if (incompatible.length > 0) {
          setCompatPick({ target, items, incompatible });
          return;
        }
      }

      await installResolved(target, items);
    },
    [installResolved],
  );

  const runCompatPick = useCallback(
    async (installAll: boolean) => {
      const pick = compatPick;
      setCompatPick(null);
      if (!pick) return;
      const skipped = new Set(pick.incompatible.map((mod) => mod.name));
      const items = installAll
        ? pick.items
        : pick.items.filter((item) => !skipped.has(item.name));
      await installResolved(pick.target, items);
    },
    [compatPick, installResolved],
  );

  const advance = useCallback(async () => {
    if (openRef.current || resolving.current) return;
    const next = queue.current.shift();
    if (next) {
      if (next.kind === "pack" && next.nested) {
        setNestedConfirm(next);
        return;
      }
      openRef.current = true;
      setCurrent(next);
      return;
    }
    if (pendingContent.current.length > 0) {
      const items = pendingContent.current;
      pendingContent.current = [];
      setPickerItems((previous) => (previous ? [...previous, ...items] : items));
      return;
    }
    setCurrent(null);
  }, []);

  const finishItem = useCallback(() => {
    openRef.current = false;
    const temp = tempPath.current;
    tempPath.current = null;
    if (temp) {
      void api.releaseDropTemp(temp).catch(() => {});
    }
    setCurrent(null);
    void advance();
  }, [advance]);

  const confirmNested = useCallback(async () => {
    const item = nestedConfirm;
    if (!item?.nested) return;
    setNestedConfirm(null);
    resolving.current = true;
    try {
      const path = await api.materializeDropEntry(
        item.nested.outer,
        item.nested.entry,
      );
      tempPath.current = path;
      const reclassified = await api.inspectDropPaths([path]);
      const resolved = reclassified.find((r) => r.kind !== "unknown") ?? null;
      if (resolved) {
        openRef.current = true;
        setCurrent(resolved);
      } else {
        toast.error("解压后无法识别嵌套压缩包内容。");
        void api.releaseDropTemp(path).catch(() => {});
        tempPath.current = null;
        void advance();
      }
    } catch (cause) {
      toast.error(String(cause));
      void advance();
    } finally {
      resolving.current = false;
    }
  }, [nestedConfirm, advance]);

  const handleDrop = useCallback(
    async (paths: string[]) => {
      if (useStore.getState().dropLock > 0) return;
      const dropped = paths.filter((path) => !isMedia(path));
      if (dropped.length === 0) return;
      setReading(true);
      try {
        const items = await api.inspectDropPaths(dropped);
        const usable = items.filter((item) => item.kind !== "unknown");
        if (usable.length === 0) {
          toast.error(
            items.find((item) => item.message)?.message ?? "无法识别拖入的内容。",
          );
          return;
        }

        const content = usable.filter((item) => item.kind === "content");
        const rest = usable.filter((item) => item.kind !== "content");
        if (content.length > 0) {
          const live = context.current;
          if (live.view === "instance" && live.selectedInstanceId) {
            void installContent(live.selectedInstanceId, content);
          } else {
            pendingContent.current.push(...content);
          }
        }
        if (rest.length > 0) {
          queue.current.push(...rest);
        }
        await advance();
      } catch (cause) {
        toast.error(String(cause));
      } finally {
        setReading(false);
      }
    },
    [advance, installContent],
  );

  useEffect(() => {
    let stop: (() => void) | undefined;
    let live = true;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter") {
          const names = payload.paths.filter((path) => !isMedia(path)).map(baseName);
          setHover(names);
        } else if (payload.type === "leave") {
          setHover([]);
        } else if (payload.type === "drop") {
          setHover([]);
          void handleDrop(payload.paths);
        }
      })
      .then((unlisten) => {
        if (live) stop = unlisten;
        else unlisten();
      })
      .catch(() => {
        /* 忽略拖放异常 */
      });
    return () => {
      live = false;
      stop?.();
    };
  }, [handleDrop]);

  const visible = hover.length > 0 || reading;
  const launcher: LauncherSource | null =
    current?.kind === "launcher" && current.launcher
      ? {
          kind: current.launcher.kind as LauncherKind,
          label: current.launcher.label,
          root: current.launcher.root,
          instance_count: 0,
        }
      : null;

  return (
    <>
      {visible && (
        <div className="pointer-events-none fixed inset-0 z-[200] grid place-items-center bg-black/55 p-10 backdrop-blur-sm">
          <div className="flex w-full max-w-md flex-col items-center gap-3 rounded-2xl border-2 border-dashed border-(--accent) bg-surface/95 px-10 py-12 text-center shadow-2xl">
            <span className="grid size-14 place-items-center rounded-2xl bg-(--accent)/15 text-(--accent)">
              {reading ? (
                <Loader2 className="size-7 animate-spin" />
              ) : (
                <PackageOpen className="size-7" />
              )}
            </span>
            <div className="font-display text-lg font-semibold text-content">
              {reading ? "正在识别拖入的内容" : "松手导入"}
            </div>
            <div className="w-full space-y-0.5 text-xs text-content-muted">
              {hover.slice(0, 3).map((name) => (
                <div key={name} className="truncate">
                  {name}
                </div>
              ))}
              {hover.length > 3 && <div>等 {hover.length} 项</div>}
            </div>
            <div className="text-[11px] text-content-faint">
              支持整合包、实例文件夹、模组、资源包、光影、世界和数据包
            </div>
          </div>
        </div>
      )}

      <ImportPackModal
        source={
          current?.kind === "pack" ? { kind: "file", value: current.path } : null
        }
        onClose={finishItem}
      />
      <MigrateModal open={!!launcher} initial={launcher} onClose={finishItem} />
      <ImportInstanceModal
        source={current?.kind === "instance" ? current.instance : null}
        onClose={finishItem}
      />
      <InstancePickerModal
        items={pickerItems}
        onSelect={(instanceId) => {
          const items = pickerItems;
          setPickerItems(null);
          if (items) void installContent(instanceId, items);
        }}
        onClose={() => setPickerItems(null)}
      />
      <WorldPickerModal
        instanceId={worldPick?.instanceId ?? null}
        onSelect={(world) => {
          const pick = worldPick;
          setWorldPick(null);
          if (pick) void installDatapacks(pick.instanceId, world, pick.items);
        }}
        onClose={() => setWorldPick(null)}
      />
      <ContentKindPickerModal
        item={kindPick ? (kindPick.items[kindPick.index] ?? null) : null}
        onSelect={(kind) => {
          const pick = kindPick;
          setKindPick(null);
          if (!pick) return;
          const updated = pick.items.map((item, index) =>
            index === pick.index
              ? { ...item, content_kind: kind, content_candidates: [] }
              : item,
          );
          void installContent(pick.target, updated);
        }}
        onClose={() => setKindPick(null)}
      />
      <NestedArchiveConfirmModal
        nested={nestedConfirm?.nested ?? null}
        onConfirm={() => void confirmNested()}
        onClose={() => setNestedConfirm(null)}
      />
      <ModCompatConfirmModal
        incompatible={compatPick?.incompatible ?? null}
        onInstallAll={() => void runCompatPick(true)}
        onSkip={() => void runCompatPick(false)}
        onClose={() => setCompatPick(null)}
      />
    </>
  );
}
