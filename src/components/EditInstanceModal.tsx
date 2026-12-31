import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { motion } from "motion/react";
import {
  Boxes,
  FolderOpen,
  ImageOff,
  ImagePlus,
  Link2,
  Loader2,
  Lock,
  Package,
  Plus,
  Trash2,
  Unlink,
  X,
} from "lucide-react";

import { api } from "../lib/api";
import { cn } from "../lib/cn";
import { LOADERS, loaderLabel } from "../lib/loader";
import { loaderIconSrc } from "../lib/instanceIcons";
import { logoSrc } from "../lib/media";
import { openFolder } from "../lib/reveal";
import { formatPlaytime, relativeTime } from "../lib/time";
import type { EnvVar, Instance, JavaInfo, LauncherSettings, ProjectSummary, Screenshot, SystemStats } from "../lib/types";
import { Banner } from "./Banner";
import { BannerLibrary } from "./BannerLibrary";
import { ConfirmDialog } from "./ConfirmDialog";
import { GcArgsField } from "./gc/GcArgsField";
import { LinkModpackModal } from "./LinkModpackModal";
import { MemoryRange } from "./MemoryRange";
import { Modal } from "./Modal";
import { Select } from "./Select";
import { SettingGroup, SettingRow, Toggle } from "./ui";
import { toast } from "sonner";

import { useStore } from "../store";

const VANILLA = "vanilla";
const JAVA_CUSTOM = "自定义路径";
const JAVA_MODES = [
  { value: "auto", label: "自动（按游戏和加载器）" },
  { value: "range", label: "指定 Java 版本范围" },
  { value: "version_folder", label: "使用版本文件夹中的 Java" },
  { value: "forced", label: "使用指定的 Java" },
];

const APPEND = "追加到默认参数";
const REPLACE = "替换默认参数";
const MODES = [APPEND, REPLACE];

function parseEnv(text: string | null): EnvVar[] {
  return (text ?? "")
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      const at = line.indexOf("=");
      return at === -1
        ? { key: line, value: "" }
        : { key: line.slice(0, at).trim(), value: line.slice(at + 1).trim() };
    });
}

function serializeEnv(entries: EnvVar[]): string {
  return entries
    .filter((entry) => entry.key.trim())
    .map((entry) => `${entry.key.trim()}=${entry.value}`)
    .join("\n");
}

function Locked({ value }: { value: string }) {
  return (
    <div
      title="由整合包决定"
      className="flex items-center gap-2 rounded-lg border border-border-soft bg-surface-3 px-3 py-2 text-sm text-content-muted"
    >
      <Lock className="size-3.5 shrink-0 text-content-faint" />
      <span className="truncate">{value}</span>
    </div>
  );
}

interface Draft {
  name: string;
  minMem: string;
  maxMem: string;
  javaPath: string;
  javaMode: string;
  javaRange: string;
  javaCustom: boolean;
  loader: string;
  loaderVersion: string | null;
  gameVersion: string;
  jvmArgs: string;
  jvmArgsMode: string;
  envVars: EnvVar[];
  envVarsMode: string;
  notes: string;
  groupId: string | null;
  wrapper: string;
  preLaunch: string;
  postExit: string;
}

function draftFrom(instance: Instance, settings: LauncherSettings | null): Draft {
  return {
    name: instance.name,
    minMem: instance.min_memory_mb?.toString() ?? "",
    maxMem: instance.max_memory_mb?.toString() ?? "",
    javaPath: instance.java_path ?? "",
    javaMode: settings?.instance_java_modes?.[instance.id] ?? (instance.java_path ? "forced" : "auto"),
    javaRange: settings?.instance_java_ranges?.[instance.id] ?? "",
    javaCustom: false,
    loader: instance.loader ?? VANILLA,
    loaderVersion: instance.loader_version ?? null,
    gameVersion: instance.version_id,
    jvmArgs: instance.jvm_args ?? "",
    jvmArgsMode: instance.jvm_args_mode ?? "append",
    envVars: parseEnv(instance.env_vars),
    envVarsMode: instance.env_vars_mode ?? "append",
    notes: instance.notes ?? "",
    groupId: null,
    wrapper: instance.wrapper_command ?? "",
    preLaunch: instance.pre_launch_command ?? "",
    postExit: instance.post_exit_command ?? "",
  };
}

type Tab = "general" | "appearance" | "installation" | "java";

const TABS: Array<{ id: Tab; label: string }> = [
  { id: "general", label: "通用" },
  { id: "appearance", label: "外观" },
  { id: "installation", label: "安装" },
  { id: "java", label: "Java" },
];

function loaderWarning(
  oldLoader: string | null,
  oldVersion: string | null,
  newLoader: string | null,
  newVersion: string | null,
): { tone: "info" | "warn" | "danger"; message: string } | null {
  if (oldLoader === newLoader && oldVersion === newVersion) return null;
  if (!oldLoader && newLoader) {
    return {
      tone: "info",
      message:
        "加载器将在下次安装时配置。保存后点击安装即可下载。",
    };
  }
  if (oldLoader && !newLoader) {
    return {
      tone: "danger",
      message:
        "切换到原版意味着已安装的模组将停止工作。它们仍留在 mods 文件夹中，但不会加载。",
    };
  }
  if (oldLoader && newLoader && oldLoader !== newLoader) {
    return {
      tone: "danger",
      message: `为 ${oldLoader} 构建的模组无法在 ${newLoader} 上运行。你需要将它们替换为 ${newLoader} 版本。`,
    };
  }
  return {
    tone: "warn",
    message:
      "更改加载器版本可能需要更新模组。某些模组锁定特定加载器版本。",
  };
}

const inputCls =
  "rounded-lg border border-border bg-void px-3 py-2 text-sm text-content outline-none transition-colors focus:border-(--accent)";

const chipCls =
  "inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface-2 px-3 py-2 text-xs font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content";

export function EditInstanceModal({
  instance,
  onClose,
}: {
  instance: Instance | null;
  onClose: () => void;
}) {
  const mediaMap = useStore((s) => s.media);
  const clearBanner = useStore((s) => s.clearBanner);
  const clearLogo = useStore((s) => s.clearLogo);
  const applyBanner = useStore((s) => s.applyBanner);
  const applyLogo = useStore((s) => s.applyLogo);
  const applyScreenshotCover = useStore((s) => s.applyScreenshotCover);
  const clearScreenshotCover = useStore((s) => s.clearScreenshotCover);
  const setAutoCover = useStore((s) => s.setAutoCover);
  const updateInstance = useStore((s) => s.updateInstance);
  const deleteInstance = useStore((s) => s.deleteInstance);
  const organization = useStore((s) => s.instanceOrganization);
  const settings = useStore((s) => s.settings);
  const moveInstanceToGroup = useStore((s) => s.moveInstanceToGroup);
  const refreshInstances = useStore((s) => s.refreshInstances);

  const [tab, setTab] = useState<Tab>("general");
  const [draft, setDraft] = useState<Draft | null>(null);
  const [draftOf, setDraftOf] = useState<string | null>(null);
  const [loaderVersions, setLoaderVersions] = useState<string[]>([]);
  const [loaderLoading, setLoaderLoading] = useState(false);
  const [gameVersions, setGameVersions] = useState<string[]>([]);
  const [javas, setJavas] = useState<JavaInfo[]>([]);
  const [stats, setStats] = useState<SystemStats | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [library, setLibrary] = useState<"banner" | "logo" | null>(null);
  const [shots, setShots] = useState<Screenshot[]>([]);
  const [shotPreviews, setShotPreviews] = useState<Record<string, string>>({});
  const [pack, setPack] = useState<ProjectSummary | null>(null);
  const [packVersion, setPackVersion] = useState<string | null>(null);
  const [unlinking, setUnlinking] = useState(false);
  const [linking, setLinking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const openFor = instance?.id ?? null;
  if (draftOf !== openFor) {
    setDraftOf(openFor);
    if (instance) {
      setDraft(draftFrom(instance, settings));
      setTab("general");
      setError(null);
    }
  }

  const set = (patch: Partial<Draft>) =>
    setDraft((current) => (current ? { ...current, ...patch } : current));

  const loader = draft?.loader ?? VANILLA;
  const gameVersion = draft?.gameVersion ?? "";

  useEffect(() => {
    const provider = instance?.pack_provider;
    const project = instance?.pack_project_id;
    const version = instance?.pack_version_id;
    if (!provider || !project) {
      setPack(null);
      setPackVersion(null);
      return;
    }
    let live = true;
    setPack(null);
    setPackVersion(null);
    api
      .resolveProjects(provider, [project])
      .then((list) => live && setPack(list[0] ?? null))
      .catch(() => {});
    if (version) {
      api
        .listProjectVersions(provider, project, "modpacks", "", null)
        .then((list) => {
          const found = list.find((entry) => entry.id === version);
          if (live) setPackVersion(found?.version_number ?? found?.name ?? null);
        })
        .catch(() => {});
    }
    return () => {
      live = false;
    };
  }, [instance?.pack_provider, instance?.pack_project_id, instance?.pack_version_id]);

  useEffect(() => {
    if (!instance) return;
    api.listJavas().then(setJavas).catch(() => {});
    api.getSystemStats().then(setStats).catch(() => {});
  }, [instance?.id]);

  useEffect(() => {
    if (!instance) return;
    let live = true;
    api
      .listVersions(true)
      .then((list) => {
        if (!live) return;
        setGameVersions(list.map((v) => v.id));
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [instance?.id]);

  useEffect(() => {
    if (!instance || loader === VANILLA || !gameVersion) {
      setLoaderVersions([]);
      return;
    }
    let live = true;
    setLoaderLoading(true);
    api
      .listLoaderVersions(loader, gameVersion)
      .then((list) => {
        if (!live) return;
        setLoaderVersions(list);
        setDraft((current) => {
          if (!current) return current;
          if (current.loaderVersion && list.includes(current.loaderVersion)) return current;
          // 保留实例当前版本，不因列表缺失而自动切换
          return current;
        });
      })
      .catch(() => live && setLoaderVersions([]))
      .finally(() => live && setLoaderLoading(false));
    return () => {
      live = false;
    };
  }, [loader, gameVersion, instance?.id]);

  useEffect(() => {
    if (!instance) return;
    let live = true;
    setShots([]);
    setShotPreviews({});
    void api
      .listScreenshots(instance.id)
      .then(async (listed) => {
        if (!live) return;
        const recent = listed.slice(0, 6);
        setShots(recent);
        const previews: Record<string, string> = {};
        for (const shot of recent) {
          if (shot.thumbnail) previews[shot.name] = convertFileSrc(shot.thumbnail);
        }
        if (live) setShotPreviews(previews);
        const pending = recent.filter((shot) => !shot.thumbnail).map((shot) => shot.name);
        if (pending.length === 0) return;
        const built = await api.ensureThumbnails(instance.id, pending);
        if (!live) return;
        setShotPreviews((current) => {
          const next = { ...current };
          for (const thumb of built) {
            if (thumb.path) next[thumb.name] = convertFileSrc(thumb.path);
          }
          return next;
        });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [instance?.id]);

  if (!instance || !draft || !settings) return null;
  const { name, minMem, maxMem, javaPath, javaMode, javaRange, javaCustom, loaderVersion, jvmArgs, jvmArgsMode, envVars, envVarsMode, notes } = draft;
  const placedIn =
    draft.groupId !== null
      ? draft.groupId
      : (organization.placements.find((p) => p.instance_id === instance.id)?.group_id ?? "");
  const groupLabels = ["无分组", ...organization.groups.map((group) => group.name)];
  const groupLabel =
    organization.groups.find((group) => group.id === placedIn)?.name ?? "无分组";
  const packLocked = !!instance.pack_project_id;
  const media = mediaMap[instance.id] ?? null;
  const logo = logoSrc(instance.logo);

  const pickScreenshotCover = async (name: string) => {
    try {
      await applyScreenshotCover(instance.id, name);
    } catch (cause) {
      toast.error(String(cause));
    }
  };

  const toggleAutoCover = async (enabled: boolean) => {
    try {
      await setAutoCover(instance.id, enabled);
    } catch (cause) {
      toast.error(String(cause));
    }
  };

  const restoreAutoCover = async () => {
    try {
      await clearScreenshotCover(instance.id);
    } catch (cause) {
      toast.error(String(cause));
    }
  };

  const memoryCeiling = Math.max(4096, stats?.total_memory_mb ?? 16384);
  const usingDefaults = !minMem.trim() && !maxMem.trim();
  const sliderMin = Number(minMem) > 0 ? Number(minMem) : settings.min_memory_mb;
  const sliderMax = Number(maxMem) > 0 ? Number(maxMem) : settings.max_memory_mb;

  const parseMem = (value: string) => {
    const trimmed = value.trim();
    if (!trimmed) return null;
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) && parsed > 0 ? Math.round(parsed) : null;
  };

  const newLoader = loader === VANILLA ? null : loader;
  const newLoaderVersion = loader === VANILLA ? null : loaderVersion;
  const versionChanged = gameVersion !== instance.version_id;
  const warnings: Array<{ tone: "info" | "warn" | "danger"; message: string }> = [];
  if (versionChanged) {
    warnings.push({
      tone: "warn",
      message: `将游戏版本改为 ${gameVersion} 需要重新安装；模组必须与新版本匹配，且在新版本打开过的世界可能无法再在 ${instance.version_id} 中加载。`,
    });
  }
  const loaderChange = loaderWarning(
    instance.loader,
    instance.loader_version,
    newLoader,
    newLoaderVersion,
  );
  if (loaderChange) warnings.push(loaderChange);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      await updateInstance(
        instance.id,
        name,
        parseMem(minMem),
        parseMem(maxMem),
        javaPath.trim() || null,
        newLoader,
        newLoaderVersion,
        gameVersion,
        javaMode,
        javaMode === "range" ? javaRange.trim() || null : null,
        jvmArgs.trim() || null,
        jvmArgsMode,
        serializeEnv(envVars) || null,
        envVarsMode,
      );
      await api.setInstanceNotes(instance.id, notes);
      await api.setInstanceLaunchTools(
        instance.id,
        draft.wrapper,
        draft.preLaunch,
        draft.postExit,
      );
      const current =
        organization.placements.find((p) => p.instance_id === instance.id)?.group_id ?? null;
      if (draft.groupId !== null && draft.groupId !== current) {
        await moveInstanceToGroup(instance.id, draft.groupId || null);
      }
      await refreshInstances();
      onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    await deleteInstance(instance.id);
    setConfirmRemove(false);
    onClose();
  };

  return (
    <Modal open onClose={onClose} size="xl" className="h-[min(680px,calc(100vh-48px))]">
      <div className="relative h-24 shrink-0 overflow-hidden">
        {media ? (
          <Banner media={media} className="h-full w-full" />
        ) : (
          <div className="h-full w-full bg-surface-2" />
        )}
        <div className="absolute inset-0 bg-linear-to-t from-surface via-surface/85 to-surface/40" />

        <div className="absolute inset-x-5 bottom-3 flex items-end gap-3">
          {logo ? (
            <img
              src={logo}
              alt=""
              className="size-11 shrink-0 rounded-xl bg-surface-3 object-cover ring-1 ring-white/10"
              draggable={false}
            />
          ) : (
            <img
              src={loaderIconSrc(instance.loader)}
              alt=""
              className="size-11 shrink-0 rounded-xl bg-surface-3 object-contain ring-1 ring-white/10"
              draggable={false}
            />
          )}
          <div className="min-w-0 flex-1">
            <div className="truncate font-display text-lg font-semibold text-content">
              {instance.name}
            </div>
            <div className="mt-0.5 flex flex-wrap items-center gap-x-2 text-[11px] text-content-faint">
              <span className="font-pixel">{instance.version_id}</span>
              <span>·</span>
              <span>{loaderLabel(instance)}</span>
              {instance.last_played_at && (
                <>
                  <span>·</span>
                  <span>游玩于 {relativeTime(instance.last_played_at)}</span>
                </>
              )}
              {formatPlaytime(instance.playtime_secs) && (
                <>
                  <span>·</span>
                  <span>{formatPlaytime(instance.playtime_secs)}</span>
                </>
              )}
            </div>
          </div>
        </div>

        <button
          onClick={onClose}
          aria-label="关闭"
          className="absolute right-3 top-3 grid size-8 place-items-center rounded-lg bg-black/40 text-white/80 backdrop-blur transition-colors hover:bg-black/70 hover:text-white"
        >
          <X className="size-4" />
        </button>
      </div>

      <div
        role="tablist"
        aria-label="实例设置"
        className="flex shrink-0 items-center gap-6 border-b border-border-soft px-5"
      >
        {TABS.map((entry) => (
          <button
            key={entry.id}
            role="tab"
            aria-selected={tab === entry.id}
            onClick={() => setTab(entry.id)}
            className={cn(
              "relative -mb-px pb-3 pt-2.5 text-sm font-medium transition-colors",
              tab === entry.id
                ? "text-content"
                : "text-content-faint hover:text-content-muted",
            )}
          >
            {entry.label}
            {tab === entry.id && (
              <motion.span
                layoutId="instance-settings-underline"
                transition={{ type: "spring", stiffness: 500, damping: 40 }}
                className="absolute inset-x-0 -bottom-px h-0.5 rounded-full bg-(--accent)"
              />
            )}
          </button>
        ))}
      </div>

      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto p-5">
        {tab === "general" && (
          <>
            <SettingGroup>
              <SettingRow label="名称" hint="在整个启动器中显示">
                <input
                  value={name}
                  onChange={(e) => set({ name: e.target.value })}
                  className={cn(inputCls, "w-64")}
                />
              </SettingRow>
              <SettingRow label="分组" hint="此实例在实例页中的位置">
                <div className="w-64">
                  <Select
                    value={groupLabel}
                    options={groupLabels}
                    onChange={(label) =>
                      set({
                        groupId:
                          organization.groups.find((group) => group.name === label)?.id ?? "",
                      })
                    }
                  />
                </div>
              </SettingRow>
              <SettingRow label="实例文件夹" hint={instance.dir} stacked>
                <button onClick={() => openFolder(instance.dir)} className={chipCls}>
                  <FolderOpen className="size-3.5" />
                  打开文件夹
                </button>
              </SettingRow>
            </SettingGroup>

            <SettingGroup
              title="备注"
              description="仅你可见。服务器地址、世界用途、不更新的内容。"
            >
              <div className="p-4">
                <textarea
                  value={notes}
                  onChange={(e) => set({ notes: e.target.value })}
                  rows={6}
                  placeholder="暂无备注"
                  className="selectable w-full resize-y rounded-lg border border-border bg-void px-3 py-2 text-sm leading-relaxed text-content outline-none transition-colors placeholder:text-content-faint focus:border-(--accent)"
                />
              </div>
            </SettingGroup>
          </>
        )}

        {tab === "appearance" && (
          <>
            <SettingGroup title="背景" description="用于游戏页和实例页的主视觉图。">
              <div className="p-4">
                <div className="h-32 overflow-hidden rounded-xl border border-border-soft">
                  {media ? (
                    <Banner media={media} className="h-full w-full" />
                  ) : (
                    <div className="grid h-full w-full place-items-center bg-surface-3 text-content-faint">
                      <Boxes className="size-6" />
                    </div>
                  )}
                </div>
                <div className="mt-3 flex flex-wrap gap-2">
                  <button onClick={() => setLibrary("banner")} className={chipCls}>
                    <ImagePlus className="size-3.5" />
                    选择背景
                  </button>
                  {media?.local && (
                    <button
                      onClick={() => clearBanner(instance.id)}
                      title="同时关闭自动截图封面"
                      className={chipCls}
                    >
                      <ImageOff className="size-3.5" />
                      移除背景
                    </button>
                  )}
                </div>
              </div>
            </SettingGroup>

            <SettingGroup
              title="游戏截图封面"
              description="使用游戏内 F2 截图，退出后自动选用最新截图作为封面。"
            >
              <div className="p-4">
                <div className="flex items-center justify-between gap-4">
                  <div className="min-w-0">
                    <div className="text-sm font-medium text-content">自动封面</div>
                    <div className="mt-0.5 text-xs text-content-faint">
                      退出后使用最新截图作为背景
                    </div>
                  </div>
                  <Toggle
                    checked={instance.auto_cover}
                    label="自动封面"
                    onChange={(value) => void toggleAutoCover(value)}
                  />
                </div>
                {shots.length > 0 ? (
                  <>
                    <div className="mt-4 flex flex-wrap gap-2">
                      {shots.map((shot) => {
                        const selected = instance.cover_screenshot === shot.name;
                        const src =
                          shotPreviews[shot.name] ?? convertFileSrc(shot.path);
                        return (
                          <button
                            key={shot.name}
                            type="button"
                            title={shot.name}
                            onClick={() => void pickScreenshotCover(shot.name)}
                            className={cn(
                              "relative h-16 w-28 overflow-hidden rounded-lg border transition-colors",
                              selected
                                ? "border-(--accent) ring-2 ring-(--accent)/30"
                                : "border-border-soft hover:border-border",
                            )}
                          >
                            <img
                              src={src}
                              alt=""
                              className="h-full w-full object-cover"
                              draggable={false}
                            />
                            {selected && (
                              <span className="absolute right-1 top-1 rounded bg-(--accent) px-1 py-0.5 text-[10px] font-semibold leading-none text-black">
                                已选
                              </span>
                            )}
                          </button>
                        );
                      })}
                    </div>
                    {instance.cover_screenshot && (
                      <button
                        type="button"
                        onClick={() => void restoreAutoCover()}
                        className={cn(chipCls, "mt-2")}
                      >
                        恢复自动
                      </button>
                    )}
                  </>
                ) : (
                  <div className="mt-3 rounded-lg border border-dashed border-border-soft px-3 py-3 text-xs text-content-faint">
                    还没有游戏截图。在游戏内按 F2 即可手动截图。
                  </div>
                )}
              </div>
            </SettingGroup>

            <SettingGroup title="图标" description="用于侧栏固定区和列表。">
              <div className="flex items-center gap-4 p-4">
                {logo ? (
                  <img
                    src={logo}
                    alt=""
                    className="size-16 shrink-0 rounded-xl bg-surface-3 object-cover"
                    draggable={false}
                  />
                ) : (
                  <span className="grid size-16 shrink-0 place-items-center rounded-xl bg-surface-3 text-content-faint">
                    <Boxes className="size-6" />
                  </span>
                )}
                <div className="flex flex-wrap gap-2">
                  <button onClick={() => setLibrary("logo")} className={chipCls}>
                    <ImagePlus className="size-3.5" />
                    {instance.logo ? "更换图标" : "添加图标"}
                  </button>
                  {instance.logo && (
                    <button onClick={() => clearLogo(instance.id)} className={chipCls}>
                      <ImageOff className="size-3.5" />
                      移除图标
                    </button>
                  )}
                </div>
              </div>
            </SettingGroup>
          </>
        )}

        {tab === "installation" && (
          <>
            {!instance.pack_project_id && (
              <SettingGroup
                title="整合包"
                description="关注某个整合包，让此实例接收其更新。"
              >
                <SettingRow
                  label="未关注整合包"
                  hint="若此实例来自整合包，请关联它，启动器将提供其更新"
                  stacked
                >
                  <button onClick={() => setLinking(true)} className={chipCls}>
                    <Link2 className="size-3.5" />
                    关联整合包
                  </button>
                </SettingRow>
              </SettingGroup>
            )}

            {instance.pack_project_id && (
              <SettingGroup
                title="整合包"
                description="此实例的来源及其更新来源。"
              >
                <div className="flex items-center gap-3 p-4">
                  <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-surface-3 text-content-faint">
                    <Package className="size-5" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm font-medium text-content">
                      {pack?.title ?? "正在读取整合包"}
                    </div>
                    <div className="truncate text-[11px] text-content-faint">
                      {instance.pack_provider === "modrinth" ? "Modrinth" : "CurseForge"}
                      {packVersion ? ` · ${packVersion}` : ""}
                    </div>
                  </div>
                  <button
                    onClick={() => setUnlinking(true)}
                    className={chipCls}
                    title="取消关注此整合包"
                  >
                    <Unlink className="size-3.5" />
                    取消关联
                  </button>
                </div>
              </SettingGroup>
            )}

            <SettingGroup
              title="版本和加载器"
              description={
                packLocked
                  ? "这些由整合包决定。请在上方取消关联后自行设置。"
                  : "更改任一项都需要重新安装后才能下次启动。"
              }
            >
              <SettingRow label="游戏版本">
                <div className="w-56">
                  {packLocked ? (
                    <Locked value={instance.version_id} />
                  ) : (
                    <Select
                      value={gameVersion || null}
                      options={gameVersions.length > 0 ? gameVersions : [instance.version_id]}
                      onChange={(value) => set({ gameVersion: value })}
                      placeholder="选择版本"
                    />
                  )}
                </div>
              </SettingRow>
              <SettingRow label="加载器">
                <div className="w-56">
                  {packLocked ? (
                    <Locked
                      value={
                        instance.loader
                          ? (LOADERS.find((l) => l.id === instance.loader)?.label ??
                            instance.loader)
                          : "Vanilla"
                      }
                    />
                  ) : (
                    <Select
                      value={
                        loader === VANILLA
                          ? "Vanilla"
                          : (LOADERS.find((l) => l.id === loader)?.label ?? loader)
                      }
                      options={["Vanilla", ...LOADERS.map((l) => l.label)]}
                      onChange={(label) => {
                        const picked = LOADERS.find((l) => l.label === label);
                        set({ loader: picked?.id ?? VANILLA });
                        if (!picked) set({ loaderVersion: null });
                      }}
                    />
                  )}
                </div>
              </SettingRow>
              <SettingRow label="加载器版本">
                <div className="w-56">
                  {packLocked ? (
                    <Locked value={instance.loader_version ?? "不适用"} />
                  ) : loader === VANILLA ? (
                    <div className="rounded-lg border border-border-soft bg-surface-3 px-3 py-2 text-sm text-content-faint">
                      不适用
                    </div>
                  ) : loaderLoading ? (
                    <div className="flex items-center gap-2 rounded-lg border border-border-soft bg-surface-3 px-3 py-2 text-sm text-content-muted">
                      <Loader2 className="size-3.5 animate-spin" />
                      加载中
                    </div>
                  ) : loaderVersions.length === 0 ? (
                    <div className="rounded-lg border border-warn/30 bg-warn/10 px-3 py-2 text-sm text-(--warn-ink)">
                      没有构建
                    </div>
                  ) : (
                    <Select
                      value={loaderVersion}
                      options={loaderVersions.slice(0, 100)}
                      onChange={(value) => set({ loaderVersion: value })}
                      placeholder="选择版本"
                    />
                  )}
                </div>
              </SettingRow>
            </SettingGroup>

            {warnings.map((warning) => (
              <div
                key={warning.message}
                className={cn(
                  "rounded-xl border px-3.5 py-3 text-xs leading-relaxed",
                  warning.tone === "danger"
                    ? "border-danger/30 bg-danger/10 text-(--danger-ink)"
                    : warning.tone === "warn"
                      ? "border-warn/30 bg-warn/10 text-(--warn-ink)"
                      : "border-border bg-surface-2 text-content-muted",
                )}
              >
                {warning.message}
              </div>
            ))}
          </>
        )}

        {tab === "java" && (
          <>
            <SettingGroup
              title="内存"
              description="两项都留空则使用启动器默认值。"
            >
              <div className="px-5 py-5">
                <div className="mb-2 flex items-end justify-between gap-4">
                  <div>
                    <div className="text-[11px] font-medium text-content-muted">最小值</div>
                    <div className="mt-1 flex items-center gap-1.5">
                      <input
                        type="number"
                        value={minMem}
                        onChange={(e) => set({ minMem: e.target.value })}
                        placeholder="默认"
                        className={cn(inputCls, "w-24 text-right tabular-nums")}
                      />
                      <span className="text-xs text-content-faint">MB</span>
                    </div>
                  </div>

                  <div className="text-right">
                    <div className="text-[11px] font-medium text-content-muted">最大值</div>
                    <div className="mt-1 flex items-center gap-1.5">
                      <input
                        type="number"
                        value={maxMem}
                        onChange={(e) => set({ maxMem: e.target.value })}
                        placeholder="默认"
                        className={cn(inputCls, "w-24 text-right tabular-nums")}
                      />
                      <span className="text-xs text-content-faint">MB</span>
                    </div>
                  </div>
                </div>

                <div className="px-1 pt-3">
                  <MemoryRange
                    min={sliderMin}
                    max={sliderMax}
                    ceiling={memoryCeiling}
                    available={stats?.available_memory_mb}
                    onChange={(low, high) => {
                      set({ minMem: String(low), maxMem: String(high) });
                      
                    }}
                  />
                </div>

                <div className="mt-4 flex items-center justify-between gap-4 border-t border-border-soft pt-3 text-[11px]">
                  <span
                    className={cn(
                      stats && sliderMax > stats.available_memory_mb && !usingDefaults
                        ? "text-(--warn-ink)"
                        : "text-content-faint",
                    )}
                  >
                    {usingDefaults
                      ? "跟随启动器默认设置"
                      : stats && sliderMax > stats.available_memory_mb
                        ? `超过当前可用空间（${(stats.available_memory_mb / 1024).toFixed(1)} GB）`
                        : `起始 ${(sliderMin / 1024).toFixed(1)} GB，不超过 ${(sliderMax / 1024).toFixed(1)} GB`}
                  </span>
                  {!usingDefaults && (
                    <button
                      onClick={() => {
                        set({ minMem: "", maxMem: "" });
                        
                      }}
                      className="shrink-0 font-medium text-content-muted transition-colors hover:text-content"
                    >
                      使用默认值
                    </button>
                  )}
                </div>
              </div>
            </SettingGroup>

            <SettingGroup title="Java">
              <SettingRow label="选择方式" stacked>
                <Select
                  value={javaMode}
                  options={JAVA_MODES.map((item) => item.label)}
                  onChange={(label) => {
                    const picked = JAVA_MODES.find((item) => item.label === label);
                    if (!picked) return;
                    set({ javaMode: picked.value, javaPath: "", javaCustom: false });
                  }}
                />
              </SettingRow>
              {javaMode === "range" && (
                <SettingRow label="版本范围" hint="例如 8+、17+、8..21、<9" stacked>
                  <input
                    value={javaRange}
                    onChange={(e) => set({ javaRange: e.target.value })}
                    placeholder="17+"
                    className={cn(inputCls, "w-full")}
                  />
                </SettingRow>
              )}
              {javaMode === "forced" && (
                <SettingRow label="运行时" hint={`在此系统上检测到 ${javas.length} 个`}>
                  <div className="w-80">
                    <Select
                      value={
                        javaCustom
                          ? JAVA_CUSTOM
                          : javas.find((j) => j.path === javaPath)
                            ? `Java ${javas.find((j) => j.path === javaPath)!.major} · ${javaPath}`
                            : JAVA_CUSTOM
                      }
                      options={[...javas.map((j) => `Java ${j.major} · ${j.path}`), JAVA_CUSTOM]}
                      onChange={(choice) => {
                        if (choice === JAVA_CUSTOM) {
                          set({ javaCustom: true });
                          return;
                        }
                        const picked = javas.find(
                          (j) => `Java ${j.major} · ${j.path}` === choice,
                        );
                        if (picked) set({ javaCustom: false, javaPath: picked.path });
                      }}
                    />
                  </div>
                </SettingRow>
              )}
              {javaMode === "forced" &&
                (javaCustom || (!!javaPath && !javas.some((j) => j.path === javaPath))) && (
                  <SettingRow label="自定义路径" hint="Java 可执行文件的路径" stacked>
                    <input
                      value={javaPath}
                      onChange={(e) => set({ javaPath: e.target.value })}
                      placeholder="/path/to/bin/java"
                      className={cn(inputCls, "w-full")}
                    />
                  </SettingRow>
                )}
            </SettingGroup>

            <SettingGroup title="Java 参数">
              <SettingRow
                label="参数"
                hint={
                  jvmArgsMode === "replace"
                    ? "单独使用，忽略启动器默认值"
                    : "追加到启动器默认参数之后"
                }
                stacked
                action={
                  <div className="w-48">
                    <Select
                      compact
                      value={jvmArgsMode === "replace" ? REPLACE : APPEND}
                      options={MODES}
                      onChange={(choice) =>
                        set({ jvmArgsMode: choice === REPLACE ? "replace" : "append" })
                      }
                    />
                  </div>
                }
              >
                <GcArgsField
                  value={jvmArgs}
                  onChange={(jvm_args) => set({ jvmArgs: jvm_args })}
                  instanceId={instance.id}
                  rows={2}
                  placeholder="-XX:+UseG1GC -Dsome.flag=true"
                  className={cn(inputCls, "w-full resize-y font-mono text-xs")}
                />
              </SettingRow>
            </SettingGroup>

            <SettingGroup
              title="启动前后"
              description="留空则跟随启动器设置。"
            >
              <SettingRow label="包装命令" hint="mangohud、gamemoderun 等" stacked>
                <input
                  value={draft.wrapper}
                  onChange={(e) => set({ wrapper: e.target.value })}
                  spellCheck={false}
                  placeholder="跟随启动器设置"
                  className={cn(inputCls, "w-full font-mono text-xs")}
                />
              </SettingRow>
              <SettingRow
                label="启动前"
                hint="失败则停止启动"
                stacked
              >
                <input
                  value={draft.preLaunch}
                  onChange={(e) => set({ preLaunch: e.target.value })}
                  spellCheck={false}
                  placeholder="跟随启动器设置"
                  className={cn(inputCls, "w-full font-mono text-xs")}
                />
              </SettingRow>
              <SettingRow label="游戏退出后" hint="失败仅记录到日志" stacked>
                <input
                  value={draft.postExit}
                  onChange={(e) => set({ postExit: e.target.value })}
                  spellCheck={false}
                  placeholder="跟随启动器设置"
                  className={cn(inputCls, "w-full font-mono text-xs")}
                />
              </SettingRow>
            </SettingGroup>

            <SettingGroup
              title="环境变量"
              description="仅应用于游戏进程。适用于切换驱动或显卡。"
            >
              <SettingRow
                label="启动时"
                hint={
                  envVarsMode === "replace"
                    ? "仅使用这些设置，忽略启动器默认值"
                    : "与启动器默认设置合并，同名项优先"
                }
              >
                <div className="w-48">
                  <Select
                    compact
                    value={envVarsMode === "replace" ? REPLACE : APPEND}
                    options={MODES}
                    onChange={(choice) =>
                      set({ envVarsMode: choice === REPLACE ? "replace" : "append" })
                    }
                  />
                </div>
              </SettingRow>

              <div className="flex flex-col gap-2 px-5 py-4">
                {envVars.length === 0 && (
                  <p className="text-xs text-content-faint">此实例未设置。</p>
                )}
                {envVars.map((entry, index) => (
                  <div key={index} className="flex items-center gap-2">
                    <input
                      value={entry.key}
                      onChange={(e) =>
                        set({
                          envVars: envVars.map((v, i) =>
                            i === index ? { ...v, key: e.target.value } : v,
                          ),
                        })
                      }
                      placeholder="MESA_GL_VERSION_OVERRIDE"
                      spellCheck={false}
                      className={cn(inputCls, "min-w-0 flex-1 font-mono text-xs")}
                    />
                    <span className="text-xs text-content-faint">=</span>
                    <input
                      value={entry.value}
                      onChange={(e) =>
                        set({
                          envVars: envVars.map((v, i) =>
                            i === index ? { ...v, value: e.target.value } : v,
                          ),
                        })
                      }
                      placeholder="4.5"
                      spellCheck={false}
                      className={cn(inputCls, "min-w-0 flex-1 font-mono text-xs")}
                    />
                    <button
                      onClick={() =>
                        set({ envVars: envVars.filter((_, i) => i !== index) })
                      }
                      title={`移除 ${entry.key || "变量"}`}
                      className="grid size-8 shrink-0 place-items-center rounded-lg text-content-faint transition-colors hover:bg-danger/15 hover:text-(--danger-ink)"
                    >
                      <Trash2 className="size-4" />
                    </button>
                  </div>
                ))}
                <button
                  onClick={() => set({ envVars: [...envVars, { key: "", value: "" }] })}
                  className={cn(chipCls, "mt-1 self-start")}
                >
                  <Plus className="size-3.5" />
                  添加变量
                </button>
              </div>
            </SettingGroup>
          </>
        )}

        {error && (
          <div className="rounded-xl border border-danger/30 bg-danger/10 px-3.5 py-3 text-sm text-(--danger-ink)">
            {error}
          </div>
        )}
      </div>

      <div className="flex items-center justify-between border-t border-border-soft px-5 py-3.5">
        <button
          onClick={() => setConfirmRemove(true)}
          disabled={busy}
          className="inline-flex items-center gap-1.5 rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-xs font-semibold text-(--danger-ink) transition-colors hover:bg-danger/20 disabled:opacity-50"
        >
          <Trash2 className="size-3.5" />
          删除实例
        </button>
        <div className="flex gap-2">
          <button
            onClick={onClose}
            className="rounded-lg border border-border bg-surface-2 px-4 py-2 text-sm font-medium text-content hover:bg-surface-3"
          >
            取消
          </button>
          <button
            onClick={save}
            disabled={busy || !name.trim()}
            className="inline-flex items-center gap-2 rounded-lg px-4 py-2 text-sm font-semibold text-black shadow-lg shadow-(color:--accent-glow) transition-all [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))] disabled:cursor-not-allowed disabled:opacity-50"
          >
            {busy && <Loader2 className="size-4 animate-spin" />}
            保存
          </button>
        </div>
      </div>

      <BannerLibrary
        open={library !== null}
        mode={library ?? "banner"}
        currentId={library === "banner" ? instance.banner_id : null}
        onClose={() => setLibrary(null)}
        onPick={async (entry) => {
          if (library === "logo") await applyLogo(instance.id, entry.id);
          else await applyBanner(instance.id, entry.id);
        }}
      />

      <LinkModpackModal
        instance={instance}
        open={linking}
        onClose={() => setLinking(false)}
      />

      <ConfirmDialog
        open={unlinking}
        nested
        tone="warn"
        title={`停止跟随 ${pack?.title ?? "此整合包"}？`}
        description="模组和配置保持原样，但改由你管理。启动器将不再为此实例提供整合包更新。"
        confirmLabel="取消关联"
        onConfirm={async () => {
          try {
            await api.unlinkModpack(instance.id);
            await useStore.getState().refreshInstances();
            toast.success(`${instance.name} 已停止跟随整合包`, {
              description: "其内容现在像普通实例一样更新。",
            });
          } catch (error) {
            toast.error("无法取消关联整合包", { description: String(error) });
          }
          setUnlinking(false);
        }}
        onCancel={() => setUnlinking(false)}
      />

      <ConfirmDialog
        open={confirmRemove}
        nested
        title={`删除 ${instance.name}？`}
        confirmLabel="删除实例"
        description="整个实例文件夹将从磁盘移除，包括世界、模组、配置和截图。此操作无法撤销。"
        onConfirm={remove}
        onCancel={() => setConfirmRemove(false)}
      />
    </Modal>
  );
}
