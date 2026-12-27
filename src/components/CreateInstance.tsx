import { useEffect, useMemo, useRef, useState } from "react";
import { ChevronRight, FileArchive, Loader2, Package, Wrench } from "lucide-react";

import { cn } from "../lib/cn";
import { api } from "../lib/api";
import { loaderIconSrc } from "../lib/instanceIcons";
import { LOADERS, isLoaderCompatible } from "../lib/loader";
import { VANILLA_CATEGORIES, groupVersions, type VanillaCategory } from "../lib/versions";
import { Modal, ModalHeader } from "./Modal";
import { Select } from "./Select";
import type { LoaderKind, VersionEntry } from "../lib/types";
import { useStore } from "../store";

type Mode = "blank" | null;

function Choice({
  icon: Icon,
  title,
  description,
  onClick,
}: {
  icon: typeof Package;
  title: string;
  description: string;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      className="group flex w-full items-center gap-3.5 rounded-xl border border-border-soft bg-surface-2/50 px-4 py-3.5 text-left transition-colors hover:border-border hover:bg-surface-2"
    >
      <span className="grid size-10 shrink-0 place-items-center rounded-xl border border-border-soft bg-surface-3 text-content-muted transition-colors group-hover:text-(--accent)">
        <Icon className="size-4.5" />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium text-content">{title}</span>
        <span className="mt-0.5 block text-[11px] leading-relaxed text-content-muted">
          {description}
        </span>
      </span>
      <ChevronRight className="size-4 shrink-0 text-content-faint transition-transform group-hover:translate-x-0.5" />
    </button>
  );
}

export function CreateInstance({
  open,
  onClose,
  onCreated,
  onImportFile,
}: {
  open: boolean;
  onClose: () => void;
  onCreated: (id: string) => void;
  onImportFile?: () => void;
}) {
  const createInstance = useStore((s) => s.createInstance);
  const installInstance = useStore((s) => s.installInstance);

  const [mode, setMode] = useState<Mode>(null);
  const [versions, setVersions] = useState<VersionEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [category, setCategory] = useState<VanillaCategory>("release");
  const [selected, setSelected] = useState<string | null>(null);
  const [name, setName] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [loader, setLoader] = useState<LoaderKind | null>(null);
  const [loaderVersions, setLoaderVersions] = useState<string[]>([]);
  const [loaderVersion, setLoaderVersion] = useState<string | null>(null);
  const [loaderLoading, setLoaderLoading] = useState(false);
  const creating = useRef(false);

  useEffect(() => {
    if (open) setMode(null);
  }, [open]);

  useEffect(() => {
    if (!open || mode !== "blank") return;
    setLoading(true);
    api
      .listVersions(true)
      .then((v) => setVersions(v))
      .finally(() => setLoading(false));
  }, [open, mode]);

  const grouped = useMemo(() => groupVersions(versions), [versions]);
  const categoryVersions = grouped[category];
  const gameVersion =
    selected && categoryVersions.some((v) => v.id === selected)
      ? selected
      : (categoryVersions[0]?.id ?? "");

  const loaderActive =
    loader && gameVersion && isLoaderCompatible(loader, gameVersion) ? loader : null;

  const versionLabels = useMemo(() => {
    const labels: Record<string, string> = {};
    if (grouped.release[0]) labels[grouped.release[0].id] = `${grouped.release[0].id} · 最新`;
    if (grouped.snapshot[0]) labels[grouped.snapshot[0].id] = `${grouped.snapshot[0].id} · 最新`;
    return labels;
  }, [grouped]);

  const autoName = useMemo(() => {
    if (!gameVersion) return "";
    const label = loaderActive
      ? (LOADERS.find((item) => item.id === loaderActive)?.label ?? loaderActive)
      : "";
    return label
      ? `${gameVersion}-${label}${loaderVersion ? ` ${loaderVersion}` : ""}`
      : gameVersion;
  }, [gameVersion, loaderActive, loaderVersion]);
  const finalName = (name ?? autoName).trim();

  useEffect(() => {
    setLoaderVersions([]);
    setLoaderVersion(null);
    if (!loaderActive || !gameVersion) return;
    let live = true;
    setLoaderLoading(true);
    api
      .listLoaderVersions(loaderActive, gameVersion)
      .then((list) => {
        if (!live) return;
        setLoaderVersions(list);
        setLoaderVersion(list[0] ?? null);
      })
      .catch(() => live && setLoaderVersions([]))
      .finally(() => live && setLoaderLoading(false));
    return () => {
      live = false;
    };
  }, [loaderActive, gameVersion]);

  const ready = !!gameVersion && finalName !== "" && (loaderActive === null || !!loaderVersion);

  const create = async () => {
    if (!gameVersion || !finalName || (loaderActive && !loaderVersion)) return;
    if (creating.current) return;
    creating.current = true;
    setBusy(true);
    try {
      const instance = await createInstance(
        finalName,
        gameVersion,
        loaderActive,
        loaderActive ? loaderVersion : null,
      );
      onCreated(instance.id);
      onClose();
      setSelected(null);
      setName(null);
      setLoader(null);
      // 创建成功后立即开始下载：复用实例卡片的 installInstance 入口，只对刚创建的实例触发一次
      if (!useStore.getState().installedIds.includes(instance.id)) {
        void installInstance(instance.id);
      }
    } finally {
      creating.current = false;
      setBusy(false);
    }
  };

  return (
    <Modal open={open} onClose={onClose} size={mode === "blank" ? "lg" : "md"} labelledBy="new-instance-title">
      <ModalHeader
        id="new-instance-title"
        title="新建实例"
        subtitle={mode === "blank" ? "选择游戏版本和加载器" : "内容来自哪里？"}
        onBack={mode === null ? undefined : () => setMode(null)}
        onClose={onClose}
      />

      {mode === null && (
        <div className="flex flex-col gap-2.5 px-5 py-5">
          <Choice
            icon={Package}
            title="浏览整合包"
            description="搜索 Modrinth 和 CurseForge，一键安装整合包及全部依赖。"
            onClick={() => {
              onClose();
              useStore.getState().openDiscover("modpacks", null);
            }}
          />
          {onImportFile && (
            <Choice
              icon={FileArchive}
              title="导入整合包文件"
              description="打开 .mrpack、CurseForge zip 或本地 pack.toml。"
              onClick={() => {
                onClose();
                onImportFile();
              }}
            />
          )}
          <Choice
            icon={Wrench}
            title="从零开始"
            description="选择 Minecraft 版本和模组加载器，然后自行添加内容。"
            onClick={() => setMode("blank")}
          />
        </div>
      )}

      {mode === "blank" && (
        <div className="glass-inset mx-4 mb-4 flex w-auto max-w-3xl flex-col gap-5 self-center rounded-[20px] p-6">
          <div className="flex flex-col gap-2">
            <span className="text-sm font-medium text-content">实例名</span>
            <input
              value={name ?? ""}
              onChange={(e) => setName(e.target.value)}
              onBlur={() => {
                if (name?.trim() === "") setName(null);
              }}
              placeholder={autoName || "实例名"}
              maxLength={48}
              className="w-full rounded-lg border border-border bg-void px-3 py-2.5 text-sm text-content outline-none transition-colors placeholder:text-content-faint focus:border-(--accent)"
            />
            <span className="text-[11px] leading-relaxed text-content-faint">
              名称便于以后识别。不改的话会跟着游戏版本和加载器版本自动起名。
            </span>
          </div>

          <div className="flex flex-col gap-2">
            <span className="text-sm font-medium text-content">游戏版本</span>
            <div className="flex flex-wrap gap-1.5">
              {VANILLA_CATEGORIES.map((item) => {
                const count = grouped[item.id].length;
                const isSelected = category === item.id;
                return (
                  <button
                    key={item.id}
                    onClick={() => {
                      setCategory(item.id);
                      setSelected(null);
                    }}
                    className={cn(
                      "relative inline-flex h-8 shrink-0 items-center gap-2 overflow-hidden rounded-lg border pr-2.5 pl-3 text-xs transition-colors",
                      isSelected
                        ? "border-lava/40 bg-lava/10 font-medium text-ember"
                        : "border-border bg-surface-2 text-content-muted hover:text-content",
                    )}
                  >
                    {isSelected && (
                      <span className="absolute left-0 top-1.5 bottom-1.5 w-[3px] rounded-r-full bg-lava" />
                    )}
                    <span className="truncate">{item.label}</span>
                    {count > 0 && (
                      <span className="shrink-0 text-[10px] tabular-nums text-content-faint">
                        {count}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
            <Select
              value={gameVersion || null}
              options={categoryVersions.map((v) => v.id)}
              onChange={setSelected}
              searchable
              searchPlaceholder="搜索版本，例如 1.21.1"
              emptyText="没有匹配的版本"
              labels={versionLabels}
              placeholder={loading ? "正在加载版本" : "选择游戏版本"}
            />
          </div>

          <div className="flex flex-col gap-2">
            <span className="text-sm font-medium text-content">模组加载器</span>
            <div className="flex flex-wrap gap-1.5">
              {[{ id: null as LoaderKind | null, label: "原版" }, ...LOADERS].map((item) => {
                const isSelected = loaderActive === item.id;
                const compatible =
                  item.id === null || !gameVersion || isLoaderCompatible(item.id, gameVersion);
                return (
                  <button
                    key={item.id ?? "vanilla"}
                    onClick={() => compatible && setLoader(item.id)}
                    disabled={!compatible}
                    title={compatible ? undefined : "此加载器不支持所选的游戏版本"}
                    className={cn(
                      "relative inline-flex h-8 shrink-0 items-center gap-2 overflow-hidden rounded-lg border px-3 text-xs transition-colors",
                      isSelected
                        ? "border-lava/40 bg-lava/10 font-medium text-ember"
                        : "border-border bg-surface-2 text-content-muted hover:text-content",
                      !compatible && "cursor-not-allowed opacity-40 hover:text-content-muted",
                    )}
                  >
                    {isSelected && (
                      <span className="absolute left-0 top-1.5 bottom-1.5 w-[3px] rounded-r-full bg-lava" />
                    )}
                    <img
                      src={loaderIconSrc(item.id)}
                      alt=""
                      draggable={false}
                      className="size-4 shrink-0 rounded-[3px] object-contain"
                    />
                    <span className="truncate">{item.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {loaderActive && (
            <div className="flex flex-col gap-2">
              <span className="text-sm font-medium text-content">加载器版本</span>
              <Select
                value={loaderVersion}
                options={loaderVersions.slice(0, 300)}
                onChange={setLoaderVersion}
                searchable={loaderVersions.length > 8}
                searchPlaceholder="搜索加载器版本"
                emptyText="没有匹配的版本"
                placeholder={loaderLoading ? "正在加载加载器版本" : "选择加载器版本"}
              />
              <span className="text-[11px] text-content-faint">
                {loaderLoading
                  ? "正在加载加载器版本"
                  : loaderVersions.length === 0
                    ? "所选游戏版本没有可用的加载器版本。"
                    : "默认优先选正式版。"}
              </span>
            </div>
          )}

          <div className="flex items-center justify-end gap-2 border-t border-border-soft pt-4">
            <button
              onClick={() => setMode(null)}
              className="rounded-lg border border-border bg-surface-2 px-4 py-2 text-sm font-medium text-content transition-colors hover:bg-surface-3"
            >
              取消
            </button>
            <button
              onClick={() => void create()}
              disabled={!ready || busy}
              className="inline-flex items-center gap-2 rounded-lg bg-linear-to-b from-lava to-lava-deep px-4 py-2 text-sm font-semibold text-black shadow-lg shadow-lava/20 transition-all hover:from-lava-bright hover:to-lava disabled:cursor-not-allowed disabled:opacity-50"
            >
              {busy && <Loader2 className="size-4 animate-spin" />}
              创建实例
            </button>
          </div>
        </div>
      )}
    </Modal>
  );
}
