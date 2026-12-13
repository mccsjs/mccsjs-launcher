import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { motion } from "motion/react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";
import {
  Bug,
  Calendar,
  Check,
  CircleCheck,
  FolderOpen,
  HardDriveDownload,
  KeyRound,
  Loader2,
  Plus,
  Radio,
  RefreshCw,
  RotateCcw,
  ScrollText,
  Sparkles,
  Tag,
  Trash2,
  TriangleAlert,
} from "lucide-react";

import { ConfirmDialog } from "../components/ConfirmDialog";
import { GcArgsField } from "../components/gc/GcArgsField";
import { MemoryRange } from "../components/MemoryRange";
import { MigrateModal } from "../components/MigrateModal";
import { Select } from "../components/Select";
import { SettingGroup, SettingRow as Row, Toggle } from "../components/ui";
import { ACCENT_PRESETS, applyTheme, DEFAULTS, isHex, themeVars } from "../lib/accent";
import { api } from "../lib/api";
import { cn } from "../lib/cn";
import { openFolder } from "../lib/reveal";
import type {
  AboutLinks,
  AccentMode,
  AppInfo,
  DownloadSourceMode,
  JavaInfo,
  EnvVar,
  LaunchPreview,
  LauncherSettings,
  LogLevel,
  MemoryStatus,
  NetworkProbe,
  ProxyMode,
  SystemStats,
  UpdateInfo,
} from "../lib/types";
import { StoragePanel } from "../components/storage/StoragePanel";
import {
  clearIgnoredUpdateVersion,
} from "../components/UpdateModal";
import {
  BUNDLED_ANNOUNCEMENTS,
  type BundledAnnouncement,
} from "../lib/announcements";
import { useStore } from "../store";
import { formatMegabytes } from "../lib/format";

const TABS = [
  { id: "general", label: "通用" },
  { id: "java", label: "Java" },
  { id: "game", label: "游戏" },
  { id: "integrations", label: "集成" },
  { id: "ai", label: "AI" },
  { id: "network", label: "网络" },
  { id: "appearance", label: "外观" },
  { id: "resources", label: "资源" },
  { id: "storage", label: "存储" },
  { id: "update", label: "更新" },
];

const ACCENT_MODES: Array<{ id: AccentMode; label: string; hint: string }> = [
  {
    id: "banner",
    label: "取自背景",
    hint: "取自你所选中实例的主色调",
  },
  { id: "custom", label: "自定义", hint: "统一使用你选择的颜色" },
  { id: "default", label: "启动器橙色", hint: "启动器自带颜色" },
];

function ColorField({
  label,
  hint,
  value,
  fallback,
  onChange,
}: {
  label: string;
  hint: string;
  value: string;
  fallback: string;
  onChange: (next: string) => void;
}) {
  const valid = isHex(value);
  return (
    <Row label={label} hint={hint} stacked>
      <label
        className="relative size-9 shrink-0 cursor-pointer overflow-hidden rounded-lg border border-border"
        style={{ background: valid ? value : fallback }}
        title="选择颜色"
      >
        <input
          type="color"
          value={valid ? value : fallback}
          onChange={(event) => onChange(event.target.value)}
          className="absolute inset-0 cursor-pointer opacity-0"
        />
      </label>
      <input
        value={value}
        onChange={(event) => onChange(event.target.value)}
        spellCheck={false}
        placeholder={fallback}
        className={cn(
          inputCls,
          "w-28 font-mono text-xs uppercase",
          !valid && "border-danger/50 text-danger",
        )}
      />
      {value.toLowerCase() !== fallback.toLowerCase() && (
        <button
          onClick={() => onChange(fallback)}
          title="恢复默认"
          className="grid size-9 shrink-0 place-items-center rounded-lg border border-border bg-surface-2 text-content-faint transition-colors hover:bg-surface-3 hover:text-content"
        >
          <RotateCcw className="size-3.5" />
        </button>
      )}
    </Row>
  );
}

function Section(props: React.ComponentProps<typeof SettingGroup>) {
  return <SettingGroup {...props} className={cn("pb-6", props.className)} />;
}

const SOURCE_LABELS: Record<DownloadSourceMode, string> = {
  auto: "自动",
  mirror_preferred: "镜像优先",
  official_preferred: "官方优先",
  official_only: "仅官方",
};

const PROXY_LABELS: Record<ProxyMode, string> = {
  system: "跟随环境变量",
  none: "Direct, no proxy",
  http: "HTTP 代理",
  socks5: "SOCKS5 代理",
};



const AUTO_DETECT = "自动检测";
const CUSTOM_PATH = "自定义路径";

const inputCls =
  "rounded-lg border border-border bg-void px-3 py-2 text-sm text-content outline-none transition-colors placeholder:text-content-faint focus:border-(--accent)";

const numberCls =
  "w-24 text-right [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none";

const chipCls =
  "inline-flex items-center gap-1.5 rounded-md border border-border bg-surface-2/80 px-2.5 py-1 text-xs font-medium text-content-muted";

const actionCls =
  "inline-flex shrink-0 items-center gap-2 rounded-lg border border-border bg-surface-2 px-3 py-2 text-xs font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content";

function GithubMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden className={className}>
      <path d="M12 .5A11.5 11.5 0 0 0 .5 12a11.5 11.5 0 0 0 7.86 10.92c.58.1.79-.25.79-.56v-1.98c-3.2.7-3.88-1.38-3.88-1.38-.53-1.34-1.29-1.7-1.29-1.7-1.05-.72.08-.7.08-.7 1.16.08 1.77 1.2 1.77 1.2 1.03 1.77 2.7 1.26 3.36.96.1-.75.4-1.26.73-1.55-2.55-.29-5.24-1.28-5.24-5.7 0-1.26.45-2.29 1.19-3.1-.12-.29-.52-1.46.11-3.05 0 0 .97-.31 3.18 1.18a11 11 0 0 1 5.79 0c2.2-1.49 3.17-1.18 3.17-1.18.63 1.59.23 2.76.12 3.05.74.81 1.18 1.84 1.18 3.1 0 4.43-2.69 5.4-5.25 5.69.41.36.78 1.06.78 2.14v3.17c0 .31.2.67.8.56A11.5 11.5 0 0 0 23.5 12 11.5 11.5 0 0 0 12 .5Z" />
    </svg>
  );
}



export function SettingsView() {
  const [migrateOpen, setMigrateOpen] = useState(false);
  const [probe, setProbe] = useState<NetworkProbe | null>(null);
  const [resetting, setResetting] = useState(false);
  const [deepReset, setDeepReset] = useState(false);
  const [aiTesting, setAiTesting] = useState(false);
  const [aiTest, setAiTest] = useState<{ ok: boolean; message: string } | null>(null);
  const [probing, setProbing] = useState(false);
  const settings = useStore((s) => s.settings);
  const logConfig = useStore((s) => s.logConfig);
  const setLogLevel = useStore((s) => s.setLogLevel);
  const setView = useStore((s) => s.setView);
  const bannerAccent = useStore((s) =>
    s.selectedInstanceId ? (s.media[s.selectedInstanceId]?.accent ?? null) : null,
  );
  const [draft, setDraft] = useState<LauncherSettings | null>(settings);
  const [javas, setJavas] = useState<JavaInfo[]>([]);
  const [rescanningJava, setRescanningJava] = useState(false);
  const [javaMajor, setJavaMajor] = useState(21);
  const [installingJava, setInstallingJava] = useState(false);
  const [javaInstallError, setJavaInstallError] = useState<string | null>(null);
  const [installedJava, setInstalledJava] = useState<JavaInfo | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [checking, setChecking] = useState(false);
  const [checked, setChecked] = useState(false);
  const [checkInfo, setCheckInfo] = useState<UpdateInfo | null>(null);
  // 历史公告只显示内置版本，线上更新公告只在更新弹窗展示
  const [history] = useState<BundledAnnouncement[]>(() => [...BUNDLED_ANNOUNCEMENTS]);
  const [saved, setSaved] = useState(false);
  const [stats, setStats] = useState<SystemStats | null>(null);
  const [memoryStatus, setMemoryStatus] = useState<MemoryStatus | null>(null);
  const [optimizingMemory, setOptimizingMemory] = useState(false);
  const [preview, setPreview] = useState<LaunchPreview | null>(null);
  const [tab, setTab] = useState(TABS[0].id);
  const [links, setLinks] = useState<AboutLinks | null>(null);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const firstRun = useRef(true);

  useEffect(() => setDraft(settings), [settings]);

  useEffect(() => {
    api.listJavas().then((list) => setJavas(list ?? [])).catch(() => {});
    api.getAppInfo().then(setAppInfo).catch(() => {});
    api.getAboutLinks().then(setLinks).catch(() => {});
    api.getSystemStats().then(setStats).catch(() => {});
    api.getMemoryStatus().then(setMemoryStatus).catch(() => {});
  }, []);

  useEffect(() => {
    const refreshJavas = () =>
      api
        .listJavas()
        .then((list) => setJavas(list ?? []))
        .catch(() => {});
    window.addEventListener("focus", refreshJavas);
    return () => window.removeEventListener("focus", refreshJavas);
  }, []);

  useEffect(() => {
    if (!draft) return;
    let live = true;
    api
      .previewLaunchArgs(draft)
      .then((next) => live && setPreview(next))
      .catch(() => live && setPreview(null));
    return () => {
      live = false;
    };
  }, [draft]);

  useEffect(() => {
    if (!draft) return;
    if (firstRun.current) {
      firstRun.current = false;
      return;
    }
    clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(async () => {
      try {
        await api.updateSettings(draft);
        useStore.setState({ settings: draft });
        setSaved(true);
        setTimeout(() => setSaved(false), 1600);
      } catch (error) {
        toast.error("无法保存设置", {
          id: "settings-save-error",
          description: String(error),
        });
        return;
      }
    }, 500);
    return () => clearTimeout(debounceRef.current);
  }, [draft]);

  useEffect(() => {
    if (draft) applyTheme(themeVars(draft, bannerAccent));
  }, [draft, bannerAccent]);

  if (!draft) return null;

  const set = (patch: Partial<LauncherSettings>) => setDraft({ ...draft, ...patch });

  const pickHomeBackground = async (clear: boolean) => {
    if (draft.home_background && clear) {
      try {
        const next = await api.setHomeBackground(null);
        set({ home_background: next.home_background });
        useStore.setState({ settings: next });
        toast.success("已恢复默认首页背景");
      } catch (error) {
        toast.error("无法恢复默认背景", { description: String(error) });
      }
      return;
    }
    const chosen = await openFileDialog({
      multiple: false,
      directory: false,
      title: "选择首页背景",
      filters: [{ name: "图片", extensions: ["png", "jpg", "jpeg", "webp", "gif"] }],
    });
    if (typeof chosen !== "string") return;
    try {
      const next = await api.setHomeBackground(chosen);
      set({ home_background: next.home_background });
      useStore.setState({ settings: next });
      toast.success("首页背景已更新");
    } catch (error) {
      toast.error("无法设置首页背景", { description: String(error) });
    }
  };

  const javaLabel = (j: JavaInfo) => `Java ${j.major} · ${j.path}`;
  const usableJavas = javas.filter((j) => !j.issue);
  const rejectedJavas = javas.filter((j) => j.issue);
  const detectedMatch = usableJavas.find((j) => j.path === draft.java_path);
  const javaMode = !draft.java_path
    ? AUTO_DETECT
    : detectedMatch
      ? javaLabel(detectedMatch)
      : CUSTOM_PATH;
  const javaOptions = [AUTO_DETECT, ...usableJavas.map(javaLabel), CUSTOM_PATH];

  const rescanJava = async () => {
    if (rescanningJava) return;
    setRescanningJava(true);
    try {
      setJavas(await api.rescanJava());
    } catch (error) {
      toast.error("无法重新检测 Java", { description: String(error) });
    } finally {
      setRescanningJava(false);
    }
  };

  const installJava = async () => {
    if (installingJava) return;
    setInstallingJava(true);
    setJavaInstallError(null);
    setInstalledJava(null);
    try {
      const installed = await api.installJavaRuntime(javaMajor);
      setJavas(await api.listJavas());
      setInstalledJava(installed);
    } catch (error) {
      setJavaInstallError(String(error));
    } finally {
      setInstallingJava(false);
    }
  };




  const setEnvVar = (index: number, next: EnvVar) =>
    setDraft({
      ...draft,
      env_vars: draft.env_vars.map((v, i) => (i === index ? next : v)),
    });

  const removeEnvVar = (index: number) =>
    setDraft({ ...draft, env_vars: draft.env_vars.filter((_, i) => i !== index) });

  const addEnvVar = () =>
    setDraft({ ...draft, env_vars: [...draft.env_vars, { key: "", value: "" }] });

  const installedMb = stats?.total_memory_mb ?? 0;
  const availableMb = stats?.available_memory_mb ?? 0;
  const memoryTotalMb = memoryStatus?.total_mb ?? installedMb;
  const memoryFreeMb = memoryStatus?.available_mb ?? availableMb;
  const memoryUsedMb = Math.max(0, memoryTotalMb - memoryFreeMb);
  const memoryAllocatedMb = draft.auto_memory
    ? (memoryStatus?.automatic_mb ?? draft.max_memory_mb)
    : draft.max_memory_mb;
  const memoryRemainMb = Math.max(0, memoryFreeMb - memoryAllocatedMb);
  const memoryUsedPct = memoryTotalMb > 0 ? (memoryUsedMb / memoryTotalMb) * 100 : 0;
  const memoryAllocPct = memoryTotalMb > 0 ? (memoryAllocatedMb / memoryTotalMb) * 100 : 0;
  const memoryHint = draft.auto_memory
    ? "自动模式每次启动按可用内存重新计算；实例单独设置优先"
    : installedMb > 0 && draft.max_memory_mb > installedMb
      ? `超过本机内存总量（${formatMegabytes(installedMb)}）`
      : availableMb > 0 && draft.max_memory_mb > availableMb
        ? `超过当前可用内存（${formatMegabytes(availableMb)}）`
        : "JVM 堆内存上限";

  const optimizeMemory = async () => {
    setOptimizingMemory(true);
    try {
      const result = await api.optimizeMemory();
      const reclaimedMb = result.reclaimed_bytes / (1024 * 1024);
      toast.success(
        reclaimedMb >= 1
          ? `已释放 ${formatMegabytes(reclaimedMb)} 内存`
          : "内存优化完成，暂无可释放的内存",
      );
      api.getMemoryStatus().then(setMemoryStatus).catch(() => {});
    } catch (error) {
      toast.error("内存优化失败", { description: String(error) });
    } finally {
      setOptimizingMemory(false);
    }
  };

  const parseNum = (value: string, fallback: number) => {
    const n = Number(value);
    return Number.isFinite(n) && n > 0 ? Math.round(n) : fallback;
  };

  return (
    <div className="flex min-h-0 flex-1">
      <aside className="flex w-28 shrink-0 flex-col overflow-y-auto border-r border-border-soft">
        <div className="px-4 pb-2 pt-4 text-[10px] font-semibold uppercase tracking-wider text-content-faint/70">
          设置
        </div>
        <div role="tablist" aria-label="设置分区" className="flex flex-col gap-0.5 px-2 pb-3">
          {TABS.map((entry) => (
            <button
              key={entry.id}
              role="tab"
              aria-selected={tab === entry.id}
              onClick={() => setTab(entry.id)}
              className={cn(
                "relative rounded-lg px-3 py-2 text-left text-[13px] font-medium transition-colors",
                tab === entry.id
                  ? "bg-surface-2 text-content"
                  : "text-content-muted hover:bg-surface-2/50 hover:text-content",
              )}
            >
              {tab === entry.id && (
                <motion.span
                  layoutId="settings-tab-indicator"
                  transition={{ type: "spring", stiffness: 500, damping: 40 }}
                  className="absolute inset-y-1.5 left-0 w-0.5 rounded-full bg-(--accent)"
                />
              )}
              {entry.label}
            </button>
          ))}
        </div>
      </aside>

      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="flex items-center justify-end gap-4 border-b border-border-soft px-8 py-3">
          <span
            className={cn(
              "inline-flex items-center gap-1.5 text-xs font-medium text-ok transition-opacity duration-300",
              saved ? "opacity-100" : "opacity-0",
            )}
          >
            <Check className="size-3.5" />
            已保存
          </span>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
        {tab === "general" && (
          <div>
        <section className="relative mb-6 overflow-hidden rounded-2xl border border-border-soft bg-surface-2/60 p-7">
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0 [background:radial-gradient(90%_170%_at_0%_0%,var(--accent-glow),transparent_65%)]"
          />
          <div className="relative flex flex-wrap items-center justify-between gap-x-8 gap-y-6">
            <div className="flex min-w-0 items-center gap-6">
              <img
                src="/icon.webp"
                alt=""
                className="size-20 shrink-0 object-contain"
                draggable={false}
              />
              <div className="min-w-0">
                <h2 className="font-display text-3xl font-semibold tracking-tight text-content">
                  mccsjs
                </h2>
                <p className="mt-1 text-sm text-content-muted">
                  快速、原生的 Minecraft 启动器。
                </p>
                <div className="mt-3.5 flex flex-wrap items-center gap-2">
                  <span className={chipCls}>
                    <Tag className="size-3.5" />
                    Version {appInfo?.version ?? "\u2026"}
                  </span>
                  {appInfo && (
                    <span className={chipCls}>
                      {appInfo.build_channel === "release"
                        ? "正式版本"
                        : "开发版本"}
                    </span>
                  )}
                </div>
              </div>
            </div>

            <div className="flex shrink-0 flex-col items-start gap-3">
              <div className="flex items-center gap-2">

                <div className="flex h-9 items-center overflow-hidden rounded-lg border border-border bg-surface-2">
                  <button
                    onClick={() => links && openUrl(links.repository)}
                    aria-label="打开代码仓库"
                    title="打开代码仓库"
                    className="grid h-full w-10 place-items-center text-content-faint transition-colors hover:bg-surface-3 hover:text-content"
                  >
                    <GithubMark className="size-4" />
                  </button>
                  <span className="h-5 w-px bg-border" />
                  <button
                    onClick={() => links && openUrl(links.issues)}
                    aria-label="报告问题"
                    title="报告问题"
                    className="grid h-full w-10 place-items-center text-content-faint transition-colors hover:bg-surface-3 hover:text-content"
                  >
                    <Bug className="size-4" />
                  </button>
                </div>
              </div>
            </div>
          </div>
        </section>

        <section className="mb-6 rounded-2xl border border-border-soft bg-surface-2/60 p-5">
          <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-4">
            <div className="flex min-w-0 items-center gap-4">
              <span className="grid size-11 shrink-0 place-items-center rounded-xl border border-border bg-surface-3 text-content-faint">
                <GithubMark className="size-5" />
              </span>
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h3 className="text-sm font-semibold text-content">Basalt Launcher</h3>
                  <span className="rounded border border-border bg-surface-2 px-1.5 py-0.5 text-[10px] font-medium text-content-muted">
                    原版项目
                  </span>
                </div>
                <p className="mt-1 text-xs text-content-muted">
                  本项目基于 Basalt Launcher 修改，遵循 GPL-3.0-only 许可证分发。
                </p>
                <div className="mt-2 flex flex-wrap items-center gap-3 text-[11px] text-content-faint">
                  <a
                    href="https://github.com/MegalithOfficial/basalt-launcher"
                    onClick={(e) => {
                      e.preventDefault();
                      void openUrl("https://github.com/MegalithOfficial/basalt-launcher");
                    }}
                    className="underline underline-offset-2 hover:text-content"
                  >
                    github.com/MegalithOfficial/basalt-launcher
                  </a>
                  <span className="text-border">·</span>
                  <span>GPL-3.0-only</span>
                </div>
              </div>
            </div>
            <div className="flex shrink-0 items-center gap-2">
              <button
                onClick={() => void openUrl("https://github.com/MegalithOfficial/basalt-launcher")}
                className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface-3 px-3 py-1.5 text-xs font-medium text-content transition-colors hover:bg-border"
              >
                <GithubMark className="size-3.5" />
                查看源码
              </button>
            </div>
          </div>
        </section>

          <div className="grid items-start gap-x-6 lg:grid-cols-2">
          <div>
          <Section
            title="迁移"
            description="从其他启动器迁移实例。"
          >
            <Row
              label="导入实例"
              hint="从 ATLauncher、Prism 或 Modrinth App 复制，原启动器不受影响"
              stacked
            >
              <button onClick={() => setMigrateOpen(true)} className={actionCls}>
                <HardDriveDownload className="size-3.5" />
                导入
              </button>
            </Row>
          </Section>
          </div>
          </div>

          <p className="mt-10 border-t border-border-soft pt-5 text-[11px] leading-relaxed text-content-faint">
            非 Minecraft 官方产品。未经 Mojang 或 Microsoft 认可，也不与其关联。
          </p>
          </div>
        )}

        {tab === "java" && (
          <div className="flex flex-wrap items-start gap-6">
          <div className="min-w-[24rem] flex-1">
          <Section
            title="Java"
            description="启动器会按版本自动匹配运行时。在此固定一个可全局覆盖。"
          >
            <Row
              label="运行时"
              hint={
                usableJavas.length > 0
                  ? `已在此系统检测到 ${usableJavas.length} 个可用运行时${
                      rejectedJavas.length > 0
                        ? `，另有 ${rejectedJavas.length} 个不可用`
                        : ""
                    }`
                  : "未检测到可用运行时"
              }
              stacked
            >
              <div className="flex w-full items-center gap-2">
                <div className="min-w-0 flex-1">
                  <Select
                    value={javaMode}
                    options={javaOptions}
                    onChange={(choice) => {
                      if (choice === AUTO_DETECT) return set({ java_path: null });
                      if (choice === CUSTOM_PATH) return set({ java_path: draft.java_path ?? "" });
                      const picked = usableJavas.find((j) => javaLabel(j) === choice);
                      if (picked) set({ java_path: picked.path });
                    }}
                  />
                </div>
                <button
                  onClick={() => void rescanJava()}
                  disabled={rescanningJava}
                  className={cn(actionCls, "shrink-0")}
                  title="重新扫描本机 Java"
                >
                  {rescanningJava ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <RefreshCw className="size-3.5" />
                  )}
                  {rescanningJava ? "正在检测" : "重新检测"}
                </button>
              </div>
              {rejectedJavas.length > 0 && (
                <div className="mt-1 space-y-1">
                  {rejectedJavas.map((java) => (
                    <p key={java.path} className="text-[11px] text-warn">
                      Java {java.major}（{java.issue}）· {java.path}
                    </p>
                  ))}
                </div>
              )}
            </Row>
            {javaMode === CUSTOM_PATH && (
              <Row label="自定义路径" hint="Java 可执行文件的路径" stacked>
                <input
                  value={draft.java_path ?? ""}
                  onChange={(e) => set({ java_path: e.target.value || null })}
                  placeholder="/path/to/bin/java"
                  className={cn(inputCls, "w-full font-mono text-xs")}
                />
              </Row>
            )}
            <Row
              label="托管运行时"
              hint="将 Eclipse Temurin 下载到启动器，不改动系统 Java"
              stacked
            >
              <div className="w-full space-y-3">
                <div className="flex flex-wrap items-center gap-2">
                  {[8, 16, 17, 21, 25].map((major) => (
                    <button
                      key={major}
                      onClick={() => {
                        setJavaMajor(major);
                        setJavaInstallError(null);
                        setInstalledJava(null);
                      }}
                      disabled={installingJava}
                      className={cn(
                        "rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors disabled:opacity-60",
                        javaMajor === major
                          ? "border-(--accent)/50 bg-(--accent-glow) text-(--accent-bright)"
                          : "border-border bg-surface-2 text-content-muted hover:text-content",
                      )}
                    >
                      Java {major}
                    </button>
                  ))}
                  <button
                    onClick={() => void installJava()}
                    disabled={installingJava}
                    className={cn(actionCls, "ml-auto")}
                  >
                    {installingJava ? (
                      <Loader2 className="size-3.5 animate-spin" />
                    ) : (
                      <HardDriveDownload className="size-3.5" />
                    )}
                    {installingJava ? "正在下载" : `下载 Java ${javaMajor}`}
                  </button>
                </div>
                <div className="flex items-center justify-between gap-3 text-[11px]">
                  <span
                    className={cn(
                      javaInstallError
                        ? "text-danger"
                        : installedJava
                          ? "text-ok"
                          : "text-content-faint",
                    )}
                  >
                    {javaInstallError ??
                      (installedJava
                        ? `Java ${installedJava.major} 已就绪，可在上方选择。`
                        : "下载会经过校验，中断后可续传。")}
                  </span>
                  <button
                    onClick={() =>
                      void openUrl(`https://adoptium.net/temurin/releases/?version=${javaMajor}`)
                    }
                    disabled={installingJava}
                    className="shrink-0 font-medium text-content-muted transition-colors hover:text-content disabled:opacity-60"
                  >
                    手动安装
                  </button>
                </div>
              </div>
            </Row>
            <Row
              label="Java 参数"
              hint="完整的 JVM 命令行。占位符会在启动时替换。"
              stacked
              action={
                appInfo && draft.jvm_args !== appInfo.default_jvm_args ? (
                  <button
                    onClick={() => set({ jvm_args: appInfo.default_jvm_args })}
                    className="text-[11px] font-medium text-content-faint transition-colors hover:text-content"
                  >
                    恢复默认
                  </button>
                ) : undefined
              }
            >
              <div className="w-full">
                <GcArgsField
                  value={draft.jvm_args}
                  onChange={(jvm_args) => set({ jvm_args })}
                  rows={4}
                  placeholder="-Xms{{min_ram}}M -Xmx{{max_ram}}M"
                  className={cn(inputCls, "w-full resize-y font-mono text-xs leading-relaxed")}
                />
                {(appInfo?.jvm_placeholders ?? []).length > 0 && (
                  <div className="mt-3 flex flex-wrap items-center gap-1.5">
                    <span className="mr-1 text-[11px] text-content-faint">插入</span>
                    {(appInfo?.jvm_placeholders ?? []).map((name) => (
                      <button
                        key={name}
                        title={`在末尾插入 {{${name}}}`}
                        onClick={() =>
                          set({ jvm_args: `${draft.jvm_args} {{${name}}}`.trim() })
                        }
                        className="rounded-md border border-border-soft bg-surface-2 px-2 py-1 font-mono text-[10px] text-content-muted transition-colors hover:border-border hover:bg-surface-3 hover:text-content"
                      >
                        {name}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </Row>
            <Row
              label="启动时忽略 Java 检查"
              hint="运行时版本低于所需版本时仍启动"
            >
              <Toggle
                label="启动时忽略 Java 检查"
                checked={draft.ignore_java_checks}
                onChange={(ignore_java_checks) => set({ ignore_java_checks })}
              />
            </Row>
          </Section>
          </div>

          <div className="min-w-[24rem] flex-1 lg:sticky lg:top-2">
            <Section
              title="生成的命令"
              description={
                preview?.pinned
                  ? "启动器将使用的内容。上方固定的运行时会原样使用。"
                  : "启动器将使用的内容。自动检测时按版本选择运行时。"
              }
            >
              <div className="overflow-x-auto p-4">
                {preview ? (
                  <code className="selectable block font-mono text-[11px] leading-relaxed">
                    <span className="block whitespace-pre-wrap text-content">
                      {preview.java} \
                    </span>
                    {preview.jvm.map((arg, i) => (
                      <span key={`jvm-${i}`} className="block whitespace-pre pl-4 text-content">
                        {arg} \
                      </span>
                    ))}
                    <span className="block whitespace-pre-wrap py-1 pl-4 text-content-faint/70">
                      类路径、原生库路径和主类由启动器在此添加
                    </span>
                    {preview.game.map((arg, i) => (
                      <span key={`game-${i}`} className="block whitespace-pre pl-4 text-content">
                        {arg}
                        {i < preview.game.length - 1 ? " \\" : ""}
                      </span>
                    ))}
                  </code>
                ) : (
                  <span className="font-mono text-[11px] text-content-faint">
                    正在生成预览
                  </span>
                )}
              </div>
            </Section>
          </div>
          </div>
        )}

        {tab === "game" && (
          <div className="gap-6 [column-fill:balance] lg:columns-2">
          <Section
            title="内存"
            description="除非实例单独覆盖，否则每次启动都会应用。"
          >
            <div className="px-5 py-5">
              <Row
                label="启动时自动分配内存"
                hint="根据可用内存和模组数量，每次启动动态调整"
              >
                <Toggle
                  label="启动时自动分配内存"
                  checked={draft.auto_memory}
                  onChange={(auto_memory) => set({ auto_memory })}
                />
              </Row>
              <Row
                label="启动游戏前优化内存"
                hint="等待 Windows 内存优化完成后再启动游戏"
              >
                <Toggle
                  label="启动游戏前优化内存"
                  checked={draft.optimize_before_launch}
                  onChange={(optimize_before_launch) => set({ optimize_before_launch })}
                />
              </Row>

              <div className={cn("mt-4", draft.auto_memory && "opacity-50")}>
                <div className="mb-2 flex items-end justify-between gap-4">
                  <div>
                    <div className="text-[11px] font-medium text-content-muted">最小值</div>
                    <div className="mt-1 flex items-center gap-1.5">
                      <input
                        type="number"
                        value={draft.min_memory_mb}
                        disabled={draft.auto_memory}
                        onChange={(e) => set({ min_memory_mb: parseNum(e.target.value, 512) })}
                        className={cn(inputCls, numberCls, "disabled:cursor-not-allowed")}
                      />
                      <span className="text-xs text-content-faint">MB</span>
                    </div>
                  </div>
                  <div className="text-right">
                    <div className="text-[11px] font-medium text-content-muted">最大值</div>
                    <div className="mt-1 flex items-center gap-1.5">
                      <input
                        type="number"
                        value={draft.max_memory_mb}
                        disabled={draft.auto_memory}
                        onChange={(e) => set({ max_memory_mb: parseNum(e.target.value, 2048) })}
                        className={cn(inputCls, numberCls, "disabled:cursor-not-allowed")}
                      />
                      <span className="text-xs text-content-faint">MB</span>
                    </div>
                  </div>
                </div>

                <div className="px-1 pt-3">
                  <MemoryRange
                    min={draft.min_memory_mb}
                    max={draft.max_memory_mb}
                    ceiling={Math.max(4096, stats?.total_memory_mb ?? 16384)}
                    available={stats?.available_memory_mb}
                    disabled={draft.auto_memory}
                    onChange={(low, high) =>
                      set({ min_memory_mb: low, max_memory_mb: high })
                    }
                  />
                </div>
              </div>

              {draft.auto_memory && (
                <div className="mt-4 border-t border-border-soft pt-3">
                  <p className="text-[11px] text-content-muted">
                    根据可用内存和已安装的模组，在每次启动时动态调整内存。
                  </p>
                  <div className="mt-2 flex h-2 w-full overflow-hidden rounded-full bg-surface-3">
                    <motion.div
                      className="bg-content-faint/50"
                      initial={{ width: 0 }}
                      animate={{ width: `${memoryUsedPct}%` }}
                      transition={{ duration: 0.7, ease: [0.22, 1, 0.36, 1] }}
                    />
                    <motion.div
                      className="bg-(--accent)"
                      initial={{ width: 0 }}
                      animate={{ width: `${memoryAllocPct}%` }}
                      transition={{
                        duration: 0.7,
                        ease: [0.22, 1, 0.36, 1],
                        delay: 0.08,
                      }}
                    />
                  </div>
                  <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-[10px] text-content-faint">
                    <span>已使用 {formatMegabytes(memoryUsedMb)}</span>
                    <span>游戏分配 {formatMegabytes(memoryAllocatedMb)}</span>
                    <span>分配后剩余 {formatMegabytes(memoryRemainMb)}</span>
                  </div>
                </div>
              )}

              <div className="mt-3 flex items-center justify-between gap-4">
                <p className="text-[11px] text-content-faint">
                  释放 Windows 中未使用的工作集和待机内存。
                </p>
                <button
                  onClick={optimizeMemory}
                  disabled={optimizingMemory}
                  className={actionCls}
                >
                  {optimizingMemory ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <Sparkles className="size-3.5" />
                  )}
                  内存优化
                </button>
              </div>

              <div className="mt-4 border-t border-border-soft pt-3 text-[11px] text-content-faint">
                {memoryHint}
              </div>
            </div>
          </Section>
          <Section
            title="游戏窗口"
            description="Minecraft 的打开方式。除非整合包覆盖，实例会继承这些设置。"
          >
            <Row label="窗口大小" hint="宽高（像素）">
              <input
                type="number"
                value={draft.window_width}
                onChange={(e) => set({ window_width: parseNum(e.target.value, 854) })}
                disabled={draft.fullscreen}
                className={cn(inputCls, numberCls, "disabled:opacity-40")}
              />
              <span className="text-xs text-content-faint">x</span>
              <input
                type="number"
                value={draft.window_height}
                onChange={(e) => set({ window_height: parseNum(e.target.value, 480) })}
                disabled={draft.fullscreen}
                className={cn(inputCls, numberCls, "disabled:opacity-40")}
              />
            </Row>
            <Row label="全屏启动" hint="忽略上方窗口大小设置">
              <Toggle
                label="全屏启动"
                checked={draft.fullscreen}
                onChange={(fullscreen) => set({ fullscreen })}
              />
            </Row>
            <Row
              label="附加游戏参数"
              hint="在启动器参数之后传给 Minecraft"
              stacked
            >
              <input
                value={draft.game_args}
                onChange={(e) => set({ game_args: e.target.value })}
                spellCheck={false}
                placeholder="--demo"
                className={cn(inputCls, "w-full font-mono text-xs")}
              />
            </Row>
          </Section>
          <Section
            title="启动前后"
            description="启动器为你执行的命令。支持 {{instance_name}}、{{game_dir}} 等占位符。"
          >
            <Row
              label="包装命令"
              hint="通过此命令运行游戏，例如 mangohud 或 gamemoderun"
              stacked
            >
              <input
                value={draft.wrapper_command}
                onChange={(e) => set({ wrapper_command: e.target.value })}
                spellCheck={false}
                placeholder="mangohud"
                className={cn(inputCls, "w-full font-mono text-xs")}
              />
            </Row>
            <Row
              label="启动前"
              hint="失败则停止启动并显示输出"
              stacked
            >
              <input
                value={draft.pre_launch_command}
                onChange={(e) => set({ pre_launch_command: e.target.value })}
                spellCheck={false}
                placeholder="systemctl --user start my-backup.service"
                className={cn(inputCls, "w-full font-mono text-xs")}
              />
            </Row>
            <Row
              label="游戏退出后"
              hint="失败仅写入日志，不做其他处理"
              stacked
            >
              <input
                value={draft.post_exit_command}
                onChange={(e) => set({ post_exit_command: e.target.value })}
                spellCheck={false}
                placeholder="notify-send 'Minecraft 已关闭'"
                className={cn(inputCls, "w-full font-mono text-xs")}
              />
            </Row>
          </Section>
          <Section
            title="环境变量"
            description="仅应用于游戏进程。适用于切换驱动或显卡。"
          >
            <div className="flex flex-col gap-2 px-5 py-4">
              {draft.env_vars.length === 0 && (
                <p className="text-xs text-content-faint">未设置。</p>
              )}
              {draft.env_vars.map((entry, index) => (
                <div key={index} className="flex items-center gap-2">
                  <input
                    value={entry.key}
                    onChange={(e) => setEnvVar(index, { ...entry, key: e.target.value })}
                    placeholder="MESA_GL_VERSION_OVERRIDE"
                    spellCheck={false}
                    className={cn(inputCls, "min-w-0 flex-1 font-mono text-xs")}
                  />
                  <span className="text-xs text-content-faint">=</span>
                  <input
                    value={entry.value}
                    onChange={(e) => setEnvVar(index, { ...entry, value: e.target.value })}
                    placeholder="4.5"
                    spellCheck={false}
                    className={cn(inputCls, "min-w-0 flex-1 font-mono text-xs")}
                  />
                  <button
                    onClick={() => removeEnvVar(index)}
                    title={`移除 ${entry.key || "变量"}`}
                    className="grid size-8 shrink-0 place-items-center rounded-lg text-content-faint transition-colors hover:bg-danger/15 hover:text-danger"
                  >
                    <Trash2 className="size-4" />
                  </button>
                </div>
              ))}
              <button
                onClick={addEnvVar}
                className={cn(actionCls, "mt-1 self-start")}
              >
                <Plus className="size-3.5" />
                添加变量
              </button>
            </div>
          </Section>
          </div>
        )}

        {tab === "integrations" && (
          <div>
          <Section
            title="集成"
            description="Modrinth 开箱即用。CurseForge 的 API 按应用分配密钥，因此需要个人密钥。"
          >
            <Row
              label="CurseForge API 密钥"
              hint={draft.curseforge_api_key ? "已设置" : "未设置，CurseForge 搜索已禁用"}
              stacked
            >
              <input
                type="password"
                value={draft.curseforge_api_key ?? ""}
                onFocus={(event) => event.currentTarget.select()}
                onChange={(e) => set({ curseforge_api_key: e.target.value || null })}
                placeholder="粘贴你的密钥"
                className={cn(inputCls, "min-w-0 flex-1")}
              />
              <button
                onClick={() => openUrl("https://console.curseforge.com/")}
                title="获取密钥"
                className="grid size-9 shrink-0 place-items-center rounded-lg border border-border bg-surface-2 text-content-faint transition-colors hover:bg-surface-3 hover:text-content"
              >
                <KeyRound className="size-4" />
              </button>
            </Row>
          </Section>
          </div>
        )}

        {tab === "ai" && (
          <Section
            title="AI 日志分析"
            description="启动失败时用 AI 分析日志。支持任何 OpenAI 兼容的接口；留空密钥则使用内置密钥。"
          >
            <Row label="名称" hint="显示在错误信息中">
              <input
                type="text"
                value={draft.ai_name}
                onChange={(e) => set({ ai_name: e.target.value })}
                placeholder="商汤 SenseNova"
                className={cn(inputCls, "min-w-0 flex-1")}
              />
            </Row>
            <Row
              label="接口地址"
              hint="OpenAI 兼容接口的基础地址，程序会自动补上 /chat/completions"
            >
              <input
                type="text"
                value={draft.ai_endpoint}
                onChange={(e) => set({ ai_endpoint: e.target.value })}
                placeholder="https://token.sensenova.cn/v1"
                className={cn(inputCls, "min-w-0 flex-1")}
              />
            </Row>
            <Row label="模型 ID" hint="接口支持的模型名称">
              <input
                type="text"
                value={draft.ai_model}
                onChange={(e) => set({ ai_model: e.target.value })}
                placeholder="sensenova-6.8-flash-lite"
                className={cn(inputCls, "min-w-0 flex-1")}
              />
            </Row>
            <Row
              label="API 密钥"
              hint={draft.ai_key ? "已设置，留空则使用内置密钥" : "留空则使用内置密钥"}
            >
              <input
                type="password"
                value={draft.ai_key ?? ""}
                onFocus={(event) => event.currentTarget.select()}
                onChange={(e) => set({ ai_key: e.target.value || null })}
                placeholder="粘贴你的密钥"
                className={cn(inputCls, "min-w-0 flex-1")}
              />
            </Row>
            <Row
              label="测试连接"
              hint={
                aiTest
                  ? aiTest.message
                  : "先保存，再用当前配置发一条最小请求验证可用性"
              }
              stacked
              action={
                aiTest && (
                  <span
                    className={cn(
                      "inline-flex items-center gap-1.5 text-xs font-medium",
                      aiTest.ok ? "text-ok" : "text-danger",
                    )}
                  >
                    {aiTest.ok ? (
                      <CircleCheck className="size-3.5" />
                    ) : (
                      <TriangleAlert className="size-3.5" />
                    )}
                    {aiTest.ok ? "可用" : "失败"}
                  </span>
                )
              }
            >
              <button
                onClick={async () => {
                  setAiTesting(true);
                  setAiTest(null);
                  try {
                    await api.updateSettings(draft);
                    await api.testAiConnection();
                    setAiTest({ ok: true, message: "连接成功，配置可用" });
                  } catch (error) {
                    setAiTest({ ok: false, message: String(error) });
                  } finally {
                    setAiTesting(false);
                  }
                }}
                disabled={aiTesting}
                className={cn(actionCls, "disabled:opacity-50")}
              >
                {aiTesting ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <Radio className="size-3.5" />
                )}
                测试连接
              </button>
            </Row>
          </Section>
        )}

        {tab === "network" && (
          <div className="gap-6 [column-fill:balance] lg:columns-2">
          <Section
            title="下载源"
            description="镜像不可用时自动回退官方源。文件始终校验哈希。"
          >
            <Row label="优先源" hint="自动：官方优先，镜像实测更快时自动切换；也可手动选择">
              <div className="w-44">
                <Select
                  compact
                  value={SOURCE_LABELS[draft.download_source_mode] ?? SOURCE_LABELS.auto}
                  options={Object.values(SOURCE_LABELS)}
                  onChange={(label) => {
                    const mode = (Object.keys(SOURCE_LABELS) as DownloadSourceMode[]).find(
                      (key) => SOURCE_LABELS[key] === label,
                    );
                    if (mode) set({ download_source_mode: mode });
                  }}
                />
              </div>
            </Row>
          </Section>
          <Section
            title="代理"
            description="代理启动器发出的所有请求。游戏本身不受影响。"
          >
            <Row label="模式" hint="system 模式读取 HTTP_PROXY 等环境变量">
              <div className="w-44">
                <Select
                  compact
                  value={PROXY_LABELS[draft.proxy_mode] ?? PROXY_LABELS.system}
                  options={Object.values(PROXY_LABELS)}
                  onChange={(label) => {
                    const mode = (Object.keys(PROXY_LABELS) as ProxyMode[]).find(
                      (key) => PROXY_LABELS[key] === label,
                    );
                    set({ proxy_mode: mode ?? "system" });
                    setProbe(null);
                  }}
                />
              </div>
            </Row>
            {(draft.proxy_mode === "http" || draft.proxy_mode === "socks5") && (
              <>
                <Row label="地址" hint="代理的主机名或地址">
                  <input
                    value={draft.proxy_host}
                    onChange={(e) => set({ proxy_host: e.target.value })}
                    placeholder="127.0.0.1"
                    spellCheck={false}
                    className={cn(inputCls, "w-56 font-mono text-xs")}
                  />
                </Row>
                <Row label="端口" hint={draft.proxy_mode === "socks5" ? "1080 by default" : "8080 by default"}>
                  <input
                    type="number"
                    value={draft.proxy_port || ""}
                    onChange={(e) => set({ proxy_port: parseNum(e.target.value, 0) })}
                    placeholder={draft.proxy_mode === "socks5" ? "1080" : "8080"}
                    className={cn(inputCls, numberCls)}
                  />
                </Row>
                <Row label="用户名" hint="代理无需认证时留空">
                  <input
                    value={draft.proxy_username}
                    onChange={(e) => set({ proxy_username: e.target.value })}
                    spellCheck={false}
                    className={cn(inputCls, "w-56")}
                  />
                </Row>
                <Row label="密码">
                  <input
                    type="password"
                    value={draft.proxy_password}
                    onFocus={(event) => event.currentTarget.select()}
                    onChange={(e) => set({ proxy_password: e.target.value })}
                    className={cn(inputCls, "w-56")}
                  />
                </Row>
              </>
            )}
            <Row
              label="测试连接"
              hint={
                probe
                  ? probe.ok
                    ? `已连接 Modrinth，用时 ${probe.millis} ms${probe.via_proxy ? "（经由代理）" : ""}`
                    : (probe.error ?? "请求失败")
                  : "先保存，再向 Modrinth 请求少量数据"
              }
              stacked
              action={
                probe && (
                  <span
                    className={cn(
                      "inline-flex items-center gap-1.5 text-xs font-medium",
                      probe.ok ? "text-ok" : "text-danger",
                    )}
                  >
                    {probe.ok ? (
                      <CircleCheck className="size-3.5" />
                    ) : (
                      <TriangleAlert className="size-3.5" />
                    )}
                    {probe.ok ? "可访问" : "无响应"}
                  </span>
                )
              }
            >
              <button
                onClick={async () => {
                  setProbing(true);
                  setProbe(null);
                  try {
                    await api.updateSettings(draft);
                    setProbe(await api.testNetwork());
                  } catch (e) {
                    setProbe({
                      ok: false,
                      status: null,
                      millis: 0,
                      via_proxy: false,
                      error: String(e),
                    });
                  } finally {
                    setProbing(false);
                  }
                }}
                disabled={probing}
                className={cn(actionCls, "disabled:opacity-50")}
              >
                {probing ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <Radio className="size-3.5" />
                )}
                测试连接
              </button>
            </Row>
          </Section>

          <Section
            title="请求"
            description="启动器对缓慢或不稳定的服务器的容忍度。"
          >
            <Row label="超时" hint="单个请求的最长耗时">
              <input
                type="number"
                value={draft.request_timeout_secs}
                onChange={(e) => set({ request_timeout_secs: parseNum(e.target.value, 45) })}
                className={cn(inputCls, numberCls)}
              />
              <span className="text-xs text-content-faint">秒</span>
            </Row>
            <Row label="重试次数" hint="放弃下载前的重试次数">
              <input
                type="number"
                min={1}
                max={10}
                value={draft.max_retries}
                onChange={(e) => set({ max_retries: parseNum(e.target.value, 10) })}
                className={cn(inputCls, numberCls)}
              />
            </Row>
            <Row
              label="接受无效证书"
              hint="仅适用于使用自有证书检查流量的代理。其他情况请保持关闭。"
            >
              <Toggle
                label="接受无效证书"
                checked={draft.allow_insecure_tls}
                onChange={(v) => set({ allow_insecure_tls: v })}
              />
            </Row>
          </Section>
          </div>
        )}

        {tab === "appearance" && (
          <div className="gap-6 [column-fill:balance] lg:columns-2">
          <Section
            title="强调色"
            description="启动器用于按钮、高亮和进度的颜色。"
          >
            {ACCENT_MODES.map((mode) => (
              <Row key={mode.id} label={mode.label} hint={mode.hint}>
                <button
                  onClick={() => set({ accent_mode: mode.id })}
                  aria-pressed={draft.accent_mode === mode.id}
                  className={cn(
                    "grid size-5 shrink-0 place-items-center rounded-full border transition-colors",
                    draft.accent_mode === mode.id
                      ? "border-(--accent) bg-(--accent) text-black"
                      : "border-border bg-surface-3 hover:border-content-faint",
                  )}
                >
                  {draft.accent_mode === mode.id && <Check className="size-3" strokeWidth={4} />}
                </button>
              </Row>
            ))}

            {draft.accent_mode === "custom" && (
              <>
                <Row label="预设" hint="下面是一个起点，你可以在下方微调" stacked>
                  <div className="flex flex-wrap gap-2">
                    {ACCENT_PRESETS.map((preset) => (
                      <button
                        key={preset}
                        onClick={() => set({ accent_color: preset })}
                        aria-label={preset}
                        title={preset}
                        style={{ background: preset }}
                        className={cn(
                          "grid size-7 place-items-center rounded-lg border transition-transform hover:scale-105",
                          draft.accent_color.toLowerCase() === preset
                            ? "border-content"
                            : "border-border",
                        )}
                      >
                        {draft.accent_color.toLowerCase() === preset && (
                          <Check className="size-3.5 text-black" strokeWidth={3} />
                        )}
                      </button>
                    ))}
                  </div>
                </Row>
                <ColorField
                  label="强调色"
                  hint="用于开始按钮、链接、进度和焦点框"
                  value={draft.accent_color}
                  fallback={DEFAULTS.accent}
                  onChange={(accent_color) => set({ accent_color })}
                />
              </>
            )}
          </Section>

          <Section
            title="状态颜色"
            description="启动器用于表示成功、需要注意或失败的颜色。"
          >
            <ColorField
              label="成功"
              hint="已验证的下载、运行中的实例、已完成的任务"
              value={draft.ok_color}
              fallback={DEFAULTS.ok}
              onChange={(ok_color) => set({ ok_color })}
            />
            <ColorField
              label="警告"
              hint="可用更新、加载器变更、已恢复的世界"
              value={draft.warn_color}
              fallback={DEFAULTS.warn}
              onChange={(warn_color) => set({ warn_color })}
            />
            <ColorField
              label="危险操作"
              hint="删除、失败任务与重置按钮"
              value={draft.danger_color}
              fallback={DEFAULTS.danger}
              onChange={(danger_color) => set({ danger_color })}
            />
          </Section>

          <Section
            title="首页背景"
            description="首页大图区域的底图。已选实例时会优先轮播实例图片。"
          >
            <Row
              label="背景图"
              hint="未选择时显示启动器自带的默认背景"
            >
              <button
                onClick={() => pickHomeBackground(draft.home_background !== null)}
                className={cn(
                  actionCls,
                  !draft.home_background && "border-(--accent) text-(--accent)",
                )}
              >
                {draft.home_background ? "更换图片" : "默认背景"}
              </button>
              {draft.home_background && (
                <button
                  onClick={() => pickHomeBackground(true)}
                  title="恢复默认背景"
                  className={cn(
                    actionCls,
                    "text-content-faint hover:text-content",
                  )}
                >
                  <RotateCcw className="size-3.5" />
                </button>
              )}
            </Row>
            {draft.home_background && (
              <img
                src={convertFileSrc(draft.home_background)}
                alt="首页背景预览"
                className="h-28 w-full rounded-lg border border-border object-cover"
              />
            )}
          </Section>

          <Section title="行为" description="启动器在使用过程中的行为。">
            <Row
              label="搜索时推荐内容"
              hint="当实例搜索未找到已安装内容时，在 Modrinth 和 CurseForge 中查找匹配项"
            >
              <Toggle
                label="搜索时推荐内容"
                checked={draft.show_suggestions}
                onChange={(show_suggestions) => set({ show_suggestions })}
              />
            </Row>
            <Row
              label="同时更新整合包内容"
              hint="整合包实例通常仅为手动添加的内容提供更新，因为下次升级时整合包会替换自身文件"
            >
              <Toggle
                label="同时更新整合包内容"
                checked={draft.pack_content_updates}
                onChange={(pack_content_updates) => set({ pack_content_updates })}
              />
            </Row>
            <Row
              label="游戏运行时最小化"
              hint="启动时隐藏启动器，最后一个实例关闭后恢复显示"
            >
              <Toggle
                label="游戏运行时最小化"
                checked={draft.minimize_on_launch}
                onChange={(minimize_on_launch) => set({ minimize_on_launch })}
              />
            </Row>
          </Section>
          </div>
        )}

        {tab === "resources" && (
          <div>
          <Section
            title="下载"
            description="启动器安装时的下载强度。"
          >
            <Row label="并发下载数" hint="安装时并行下载的文件数">
              <input
                type="number"
                min={1}
                max={256}
                value={draft.concurrent_downloads}
                onChange={(e) =>
                  set({ concurrent_downloads: parseNum(e.target.value, 64) })
                }
                className={cn(inputCls, numberCls)}
              />
            </Row>
          </Section>
          <Section
            title="诊断"
            description="日志写入磁盘并保留七天。复现问题前请提高日志级别。"
          >
            <Row
              label="截图级别"
              hint={
                logConfig?.env_override
                  ? `已被 MCL_LOG=${logConfig.env_override} 覆盖`
                  : "写入日志文件的详细程度"
              }
            >
              <div className="w-32">
                <Select
                  value={logConfig?.level ?? draft.log_level}
                  options={logConfig?.levels ?? ["error", "warn", "info", "debug", "trace"]}
                  onChange={(level) => void setLogLevel(level as LogLevel)}
                />
              </div>
            </Row>
            <Row label="日志文件" hint={logConfig?.file ?? "正在解析"} stacked>
              <button onClick={() => setView("logs")} className={actionCls}>
                <ScrollText className="size-3.5" />
                查看日志
              </button>
              <button
                onClick={() => logConfig && openFolder(logConfig.directory)}
                className={actionCls}
              >
                <FolderOpen className="size-3.5" />
                打开文件夹
              </button>
            </Row>
          </Section>
          </div>
        )}

        {tab === "storage" && (
          <div>
            <StoragePanel />
            <div className="mt-8 flex flex-wrap items-center gap-x-4 gap-y-3 rounded-2xl border border-border-soft bg-surface-2/60 px-4 py-3">
              <div className="min-w-0 flex-1">
                <p className="text-[10px] font-semibold uppercase tracking-wider text-content-faint">
                  数据目录
                </p>
                <p className="selectable mt-0.5 break-all font-mono text-[11px] text-content-muted">
                  {appInfo?.data_dir ?? "正在解析"}
                </p>
              </div>
              <button
                onClick={() => appInfo && openFolder(appInfo.data_dir)}
                className={actionCls}
              >
                <FolderOpen className="size-3.5" />
                打开文件夹
              </button>
              <button
                onClick={async () => {
                  try {
                    const report = await api.scanLocalVersions();
                    await useStore.getState().refreshInstances();
                    toast.success(
                      `已导入 ${report.registered.length} 个版本，跳过 ${report.skipped.length} 个`,
                    );
                  } catch (error) {
                    toast.error("扫描失败", { description: String(error) });
                  }
                }}
                className={actionCls}
              >
                <Plus className="size-3.5" />
                扫描版本
              </button>
              <span className="h-6 w-px shrink-0 bg-border-soft" />
              <button
                onClick={() => setResetting(true)}
                title="删除所有实例及其世界、账户、皮肤和全部设置，然后重启进入设置"
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg px-3 py-2 text-xs font-medium text-content-faint transition-colors hover:bg-danger/10 hover:text-danger"
              >
                <TriangleAlert className="size-3.5" />
                重置启动器
              </button>
            </div>
          </div>
        )}

        {tab === "update" && (
          <div>
            {/* 版本信息 */}
            <Section title="版本信息" description="当前启动器版本与最新可用版本。">
              <div className="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
                <div>
                  <div className="text-xs text-content-faint">当前版本</div>
                  <div className="mt-1 font-display text-xl font-bold text-content">
                    v{appInfo?.version ?? "…"}
                  </div>
                </div>
                {checkInfo ? (
                  <div className="text-right">
                    <div className="text-xs text-content-faint">最新版本</div>
                    <div className="mt-1 font-display text-xl font-bold text-ok">
                      v{checkInfo.version}
                    </div>
                  </div>
                ) : checked ? (
                  <div className="text-right">
                    <div className="text-xs text-content-faint">最新版本</div>
                    <div className="mt-1 text-sm text-content-faint">已是最新</div>
                  </div>
                ) : null}
              </div>
            </Section>

            {/* 检查更新 */}
            <Section title="检查更新" description="点击检查是否有新版本可用。">
              <div className="flex flex-wrap items-center gap-3 px-5 py-4">
                <button
                  onClick={async () => {
                    setChecking(true);
                    try {
                      const info = await api.checkAppUpdate(appInfo?.build_channel ?? "release");
                      setCheckInfo(info);
                      setChecked(true);
                      if (info) {
                        clearIgnoredUpdateVersion(info.version);
                        useStore.setState({ pendingUpdate: info });
                      }
                    } catch {
                      setCheckInfo(null);
                      setChecked(true);
                    } finally {
                      setChecking(false);
                    }
                  }}
                  disabled={checking}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface-2 px-4 py-2 text-sm font-medium text-content transition-colors hover:bg-surface-3 disabled:opacity-50"
                >
                  <RefreshCw className={cn("size-3.5", checking && "animate-spin")} />
                  {checking ? "正在检查…" : "检查更新"}
                </button>
                {checkInfo && (
                  <span className="text-xs text-ok">发现新版本 v{checkInfo.version}</span>
                )}
                {!checkInfo && checked && (
                  <span className="text-xs text-content-faint">已是最新版本。</span>
                )}
              </div>
            </Section>

            {/* 历史公告 */}
            {history.length > 0 && (
              <Section title="历史公告" description="浏览过去的更新公告。">
                <div className="flex flex-col gap-2 px-5 py-4">
                  {history.map((entry) => (
                    <details
                      key={entry.version}
                      className="group rounded-xl border border-border bg-surface-2/60"
                    >
                      <summary className="flex cursor-pointer list-none items-center gap-3 px-4 py-3 text-left transition-colors hover:bg-surface-3">
                        <div className="flex min-w-0 flex-1 flex-col gap-1">
                          <span className="truncate text-sm font-semibold text-content transition-colors group-hover:text-(--accent-bright)">
                            v{entry.version}
                          </span>
                          <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-content-faint">
                            <span className="rounded border border-border bg-surface-3 px-1.5 py-0.5 text-[10px] font-medium text-content-muted">
                              v{entry.version}
                            </span>
                            {entry.published_at && (
                              <span className="flex items-center gap-1">
                                <Calendar className="size-3" />
                                {entry.published_at.slice(0, 10)}
                              </span>
                            )}
                          </div>
                        </div>
                      </summary>
                      <div className="border-t border-border-soft px-4 py-3 text-sm leading-relaxed text-content-muted whitespace-pre-wrap">
                        {entry.notes ?? "暂无更新内容。"}
                      </div>
                    </details>
                  ))}
                </div>
              </Section>
            )}
          </div>
        )}
      <MigrateModal open={migrateOpen} onClose={() => setMigrateOpen(false)} />

      <ConfirmDialog
        open={resetting}
        title="重置启动器？"
        description="所有实例及其世界、模组和配置都会清除，账户、皮肤和设置也会一并删除。启动器将重启并进入初次设置。"
        confirmLabel="重置并重启"
        requireText="reset"
        onConfirm={async () => {
          await api.resetLauncher(deepReset);
        }}
        onCancel={() => {
          setResetting(false);
          setDeepReset(false);
        }}
      >
        <button
          onClick={() => setDeepReset((v) => !v)}
          className="flex w-full items-center gap-2.5 rounded-lg px-1.5 py-1.5 text-left transition-colors hover:bg-surface-2"
        >
          <span
            className={cn(
              "grid size-4 shrink-0 place-items-center rounded border",
              deepReset ? "border-danger bg-danger/20 text-danger" : "border-border bg-surface-3",
            )}
          >
            {deepReset && <Check className="size-3" strokeWidth={3} />}
          </span>
          <span className="min-w-0 flex-1">
            <span className="block text-xs font-medium text-content">
              同时删除已下载的游戏文件
            </span>
            <span className="block text-[11px] text-content-faint">
              版本、库、资源和 Java 运行时将在下次启动时重新下载
            </span>
          </span>
        </button>
      </ConfirmDialog>
        </div>
      </div>
    </div>
  );
}
