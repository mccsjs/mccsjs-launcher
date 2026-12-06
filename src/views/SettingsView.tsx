import { useEffect, useRef, useState } from "react";
import { motion } from "motion/react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";
import {
  ArrowUpCircle,
  Bug,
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
import { MemoryRange } from "../components/MemoryRange";
import { MigrateModal } from "../components/MigrateModal";
import { Select } from "../components/Select";
import { SettingGroup, SettingRow as Row, Toggle } from "../components/ui";
import { DiscordPreview } from "../components/DiscordPreview";
import { ACCENT_PRESETS, applyTheme, DEFAULTS, isHex, themeVars } from "../lib/accent";
import { api } from "../lib/api";
import { cn } from "../lib/cn";
import { openFolder } from "../lib/reveal";
import type {
  AboutLinks,
  AccentMode,
  AppInfo,
  JavaInfo,
  EnvVar,
  LaunchPreview,
  LauncherSettings,
  LogLevel,
  NetworkProbe,
  ProxyMode,
  ServerConsoleLayout,
  ServerShutdown,
  SystemStats,
  UpdateInfo,
} from "../lib/types";
import { StoragePanel } from "../components/storage/StoragePanel";
import { useStore } from "../store";
import { formatMegabytes } from "../lib/format";

const TABS = [
  { id: "general", label: "General" },
  { id: "java", label: "Java" },
  { id: "game", label: "Game" },
  { id: "servers", label: "服务器" },
  { id: "integrations", label: "集成" },
  { id: "network", label: "Network" },
  { id: "appearance", label: "外观" },
  { id: "resources", label: "Resources" },
  { id: "storage", label: "Storage" },
];

const DISCORD_LINES = [
  { key: "discord_rpc_show_version", label: "版本和加载器" },
  { key: "discord_rpc_show_streak", label: "Streak" },
  { key: "discord_rpc_show_logo", label: "整合包图标" },
] as const;

const ACCENT_MODES: Array<{ id: AccentMode; label: string; hint: string }> = [
  {
    id: "banner",
    label: "取自横幅",
    hint: "取自你所选中实例的主色调",
  },
  { id: "custom", label: "Custom", hint: "统一使用你选择的颜色" },
  { id: "default", label: "Basalt 橙色", hint: "Basalt 自带颜色" },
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

const PROXY_LABELS: Record<ProxyMode, string> = {
  system: "使用系统设置",
  none: "Direct, no proxy",
  http: "HTTP 代理",
  socks5: "SOCKS5 代理",
};

const SHUTDOWN_ASK = "关闭前询问";
const SHUTDOWN_STOP = "停止并关闭";
const SHUTDOWN_LEAVE = "保持运行";
const SHUTDOWN_LABELS: Record<ServerShutdown, string> = {
  ask: SHUTDOWN_ASK,
  stop: SHUTDOWN_STOP,
  leave: SHUTDOWN_LEAVE,
};

const CONSOLE_LAYOUTS: Record<ServerConsoleLayout, { label: string; hint: string }> = {
  sidebar: {
    label: "Beside",
    hint: "Charts, address and who is online sit in a column next to the console",
  },
  below: {
    label: "Below",
    hint: "Memory, CPU and players sit under the console as wide panels",
  },
  header: {
    label: "在标题栏",
    hint: "标题栏中显示一条简洁信息，控制台占满整页",
  },
};

const AUTO_DETECT = "Auto-detect";
const CUSTOM_PATH = "自定义路径";

const inputCls =
  "rounded-lg border border-border bg-void px-3 py-2 text-sm text-content outline-none transition-colors placeholder:text-content-faint focus:border-(--accent)";

const AIKAR_FLAGS =
  "-Xms{{min_ram}}M -Xmx{{max_ram}}M -XX:+UseG1GC -XX:+ParallelRefProcEnabled " +
  "-XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC " +
  "-XX:+AlwaysPreTouch -XX:G1NewSizePercent=30 -XX:G1MaxNewSizePercent=40 " +
  "-XX:G1HeapRegionSize=8M -XX:G1ReservePercent=20 -XX:G1HeapWastePercent=5 " +
  "-XX:G1MixedGCCountTarget=4 -XX:InitiatingHeapOccupancyPercent=15 " +
  "-XX:G1MixedGCLiveThresholdPercent=90 -XX:G1RSetUpdatingPauseTimePercent=5 " +
  "-XX:SurvivorRatio=32 -XX:+PerfDisableSharedMem -XX:MaxTenuringThreshold=1";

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

function DiscordMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden className={className}>
      <path d="M20.317 4.37a19.79 19.79 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.865-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.74 19.74 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.058a.082.082 0 0 0 .031.056 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.874-1.295 1.226-1.994a.076.076 0 0 0-.041-.106 13.1 13.1 0 0 1-1.872-.892.077.077 0 0 1-.008-.128c.126-.094.252-.192.372-.291a.074.074 0 0 1 .078-.011c3.928 1.793 8.18 1.793 12.061 0a.074.074 0 0 1 .079.01c.12.099.246.198.373.292a.077.077 0 0 1-.007.128c-.598.349-1.22.645-1.873.891a.077.077 0 0 0-.04.107c.36.698.772 1.362 1.225 1.993a.076.076 0 0 0 .084.029 19.84 19.84 0 0 0 6.002-3.03.077.077 0 0 0 .032-.055c.5-5.177-.838-9.674-3.549-13.66a.06.06 0 0 0-.031-.029ZM8.02 15.331c-1.183 0-2.157-1.086-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.211 0 2.176 1.095 2.157 2.419 0 1.333-.956 2.419-2.157 2.419Zm7.975 0c-1.183 0-2.157-1.086-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.211 0 2.176 1.095 2.157 2.419 0 1.333-.946 2.419-2.157 2.419Z" />
    </svg>
  );
}


export function SettingsView() {
  const [migrateOpen, setMigrateOpen] = useState(false);
  const [probe, setProbe] = useState<NetworkProbe | null>(null);
  const [resetting, setResetting] = useState(false);
  const [deepReset, setDeepReset] = useState(false);
  const [probing, setProbing] = useState(false);
  const settings = useStore((s) => s.settings);
  const logConfig = useStore((s) => s.logConfig);
  const setLogLevel = useStore((s) => s.setLogLevel);
  const setView = useStore((s) => s.setView);
  const appUpdateStatus = useStore((s) => s.appUpdateStatus);
  const downloadAppUpdate = useStore((s) => s.downloadAppUpdate);
  const installAppUpdate = useStore((s) => s.installAppUpdate);
  const bannerAccent = useStore((s) =>
    s.selectedInstanceId ? (s.media[s.selectedInstanceId]?.accent ?? null) : null,
  );
  const [draft, setDraft] = useState<LauncherSettings | null>(settings);
  const [javas, setJavas] = useState<JavaInfo[]>([]);
  const [javaMajor, setJavaMajor] = useState(21);
  const [installingJava, setInstallingJava] = useState(false);
  const [javaInstallError, setJavaInstallError] = useState<string | null>(null);
  const [installedJava, setInstalledJava] = useState<JavaInfo | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [saved, setSaved] = useState(false);
  const [stats, setStats] = useState<SystemStats | null>(null);
  const [preview, setPreview] = useState<LaunchPreview | null>(null);
  const [tab, setTab] = useState(TABS[0].id);
  const [links, setLinks] = useState<AboutLinks | null>(null);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkFailed, setCheckFailed] = useState(false);
  const [reconnecting, setReconnecting] = useState(false);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const firstRun = useRef(true);
  const discordReady =
    (draft?.discord_app_id ?? "").trim().length > 0 || appInfo?.bundled_discord_app_id === true;

  useEffect(() => setDraft(settings), [settings]);

  useEffect(() => {
    api.listJavas().then((list) => setJavas(list ?? [])).catch(() => {});
    api.getAppInfo().then(setAppInfo).catch(() => {});
    api.getAboutLinks().then(setLinks).catch(() => {});
    api.getSystemStats().then(setStats).catch(() => {});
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

  const javaLabel = (j: JavaInfo) => `Java ${j.major} · ${j.path}`;
  const detectedMatch = javas.find((j) => j.path === draft.java_path);
  const javaMode = !draft.java_path
    ? AUTO_DETECT
    : detectedMatch
      ? javaLabel(detectedMatch)
      : CUSTOM_PATH;
  const javaOptions = [AUTO_DETECT, ...javas.map(javaLabel), CUSTOM_PATH];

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

  const checkUpdates = async () => {
    setChecking(true);
    setCheckFailed(false);
    try {
      setUpdate(await api.checkForUpdates());
    } catch {
      setCheckFailed(true);
    } finally {
      setChecking(false);
    }
  };

  const applyUpdate = async () => {
    const info = appUpdateStatus?.info ?? update;
    if (!info?.update_available || !info.latest) return;
    if (appUpdateStatus?.phase === "downloading") return;
    if (appUpdateStatus?.phase === "ready") {
      try {
        await installAppUpdate();
      } catch (error) {
        toast.error("Basalt 无法重启以完成更新", {
          description: String(error),
        });
      }
      return;
    }
    if (info.install_source.policy !== "self_managed") {
      if (info.notes_url) await openUrl(info.notes_url);
      return;
    }
    try {
      await downloadAppUpdate();
    } catch (error) {
      toast.error("更新下载失败", { description: String(error) });
    }
  };

  const visibleUpdate = appUpdateStatus?.info ?? update;
  const updateDownloading = appUpdateStatus?.phase === "downloading";
  const updateReady = appUpdateStatus?.phase === "ready";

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
  const memoryHint =
    installedMb > 0 && draft.max_memory_mb > installedMb
      ? `more memory than this system has (${formatMegabytes(installedMb)})`
      : availableMb > 0 && draft.max_memory_mb > availableMb
        ? `more than is free right now (${formatMegabytes(availableMb)})`
        : "JVM 堆内存上限";

  const parseNum = (value: string, fallback: number) => {
    const n = Number(value);
    return Number.isFinite(n) && n > 0 ? Math.round(n) : fallback;
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center justify-between gap-4 border-b border-border-soft px-8 py-3.5">
        <h1 className="font-display text-[1rem] font-semibold tracking-tight text-content">
          Settings
        </h1>
        <span
          className={cn(
            "inline-flex items-center gap-1.5 text-xs font-medium text-ok transition-opacity duration-300",
            saved ? "opacity-100" : "opacity-0",
          )}
        >
          <Check className="size-3.5" />
          Saved
        </span>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
        <div
          role="tablist"
          aria-label="设置分区"
          className="mb-6 flex flex-wrap items-center gap-6 border-b border-border-soft"
        >
          {TABS.map((entry) => (
            <button
              key={entry.id}
              role="tab"
              aria-selected={tab === entry.id}
              onClick={() => setTab(entry.id)}
              className={cn(
                "relative -mb-px pb-3 pt-1 text-sm font-medium transition-colors",
                tab === entry.id
                  ? "text-content"
                  : "text-content-faint hover:text-content-muted",
              )}
            >
              {entry.label}
              {tab === entry.id && (
                <motion.span
                  layoutId="settings-tab-underline"
                  transition={{ type: "spring", stiffness: 500, damping: 40 }}
                  className="absolute inset-x-0 -bottom-px h-0.5 rounded-full bg-(--accent)"
                />
              )}
            </button>
          ))}
        </div>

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
                src="/logo.png"
                alt=""
                className="size-20 shrink-0 object-contain"
                draggable={false}
              />
              <div className="min-w-0">
                <h2 className="font-display text-3xl font-semibold tracking-tight text-content">
                  Basalt
                </h2>
                <p className="mt-1 text-sm text-content-muted">
                  A fast, native Minecraft launcher.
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
              {visibleUpdate?.update_available && visibleUpdate.latest ? (
                <div className="flex max-w-80 flex-col items-start gap-1.5">
                  <button
                    onClick={() => void applyUpdate()}
                    disabled={updateDownloading}
                    className="inline-flex items-center gap-2 rounded-lg px-3.5 py-2 text-xs font-semibold text-black shadow-lg shadow-(color:--accent-glow) transition-all active:scale-[0.98] disabled:cursor-wait disabled:opacity-70 [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))]"
                  >
                    {updateDownloading ? (
                      <Loader2 className="size-4 animate-spin" />
                    ) : (
                      <ArrowUpCircle className="size-4" />
                    )}
                    {updateDownloading
                      ? "正在下载中心下载"
                      : updateReady
                        ? "重启并更新"
                        : visibleUpdate.install_source.policy === "self_managed"
                          ? `Download ${visibleUpdate.latest}`
                          : `View ${visibleUpdate.latest}`}
                  </button>
                  <span className="text-[11px] leading-relaxed text-content-faint">
                    {updateReady
                      ? "签名更新已验证，可以安装。"
                      : visibleUpdate.install_source.update_hint}
                  </span>
                </div>
              ) : (
                <div className="inline-flex items-center gap-1.5 text-xs text-content-faint">
                  {checking ? (
                    <>
                      <RefreshCw className="size-3.5 animate-spin" />
                      Checking for updates
                    </>
                  ) : checkFailed ? (
                    <span className="text-warn">无法连接 GitHub</span>
                  ) : visibleUpdate ? (
                    <>
                      <CircleCheck className="size-3.5 text-ok" />
                      {visibleUpdate.latest
                        ? "你已是最新版本"
                        : "尚未发布版本"}
                    </>
                  ) : (
                    "检查是否有新版本"
                  )}
                </div>
              )}

              <div className="flex items-center gap-2">
                <button
                  onClick={() => void checkUpdates()}
                  disabled={checking}
                  className={cn(
                    "inline-flex h-9 items-center gap-2 rounded-lg border border-border bg-surface-2 px-3.5 text-xs font-medium text-content transition-colors hover:bg-surface-3",
                    checking && "cursor-not-allowed opacity-50",
                  )}
                >
                  <RefreshCw className={cn("size-3.5", checking && "animate-spin")} />
                  Check for updates
                </button>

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
                  <span className="h-5 w-px bg-border" />
                  <button
                    onClick={() => links && openUrl(links.discord)}
                    aria-label="加入 Discord 服务器"
                    title="加入 Discord 服务器"
                    className="grid h-full w-10 place-items-center text-content-faint transition-colors hover:bg-surface-3 hover:text-content"
                  >
                    <DiscordMark className="size-4" />
                  </button>
                </div>
              </div>
            </div>
          </div>
        </section>

          <div className="grid items-start gap-x-6 lg:grid-cols-2">
          <div>
          <Section
            title="更新"
            description="选择 Basalt 查找新版启动器的方式。"
          >
            <Row
              label="自动检查更新"
              hint="在后台定期检查。你仍可通过上方手动检查。"
            >
              <Toggle
                label="自动检查更新"
                checked={draft.auto_update_checks}
                onChange={(auto_update_checks) => set({ auto_update_checks })}
              />
            </Row>
          </Section>
          </div>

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
                Import
              </button>
            </Row>
            {appInfo?.build_channel === "dev" && (
              <Row
                label="重新运行设置"
                hint="从一开始就引导完成首次启动步骤"
                stacked
              >
                <button onClick={() => set({ onboarded: false })} className={actionCls}>
                  <Sparkles className="size-3.5" />
                  Start setup
                </button>
              </Row>
            )}
          </Section>
          </div>
          </div>

          <p className="mt-10 border-t border-border-soft pt-5 text-[11px] leading-relaxed text-content-faint">
            Not an official Minecraft product. Not approved by or associated with Mojang
            or Microsoft.
          </p>
          </div>
        )}

        {tab === "java" && (
          <div className="flex flex-wrap items-start gap-6">
          <div className="min-w-[24rem] flex-1">
          <Section
            title="Java"
            description="Basalt 会按版本自动匹配运行时。在此固定一个可全局覆盖。"
          >
            <Row
              label="运行时"
              hint={
                javas.length > 0
                  ? `${javas.length} detected on this system`
                  : "未检测到运行时"
              }
              stacked
            >
              <div className="w-full">
                <Select
                  value={javaMode}
                  options={javaOptions}
                  onChange={(choice) => {
                    if (choice === AUTO_DETECT) return set({ java_path: null });
                    if (choice === CUSTOM_PATH) return set({ java_path: draft.java_path ?? "" });
                    const picked = javas.find((j) => javaLabel(j) === choice);
                    if (picked) set({ java_path: picked.path });
                  }}
                />
              </div>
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
              hint="将 Eclipse Temurin 下载到 Basalt，不改动系统 Java"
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
                    {installingJava ? "Downloading" : `Download Java ${javaMajor}`}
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
                        ? `Java ${installedJava.major} is ready and available above.`
                        : "下载会经过校验，中断后可续传。")}
                  </span>
                  <button
                    onClick={() =>
                      void openUrl(`https://adoptium.net/temurin/releases/?version=${javaMajor}`)
                    }
                    disabled={installingJava}
                    className="shrink-0 font-medium text-content-muted transition-colors hover:text-content disabled:opacity-60"
                  >
                    Install manually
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
                    Reset to default
                  </button>
                ) : undefined
              }
            >
              <div className="w-full">
                <textarea
                  value={draft.jvm_args}
                  onChange={(e) => set({ jvm_args: e.target.value })}
                  spellCheck={false}
                  rows={4}
                  placeholder={appInfo?.default_jvm_args ?? ""}
                  className={cn(inputCls, "w-full resize-y font-mono text-xs leading-relaxed")}
                />
                {(appInfo?.jvm_placeholders ?? []).length > 0 && (
                  <div className="mt-3 flex flex-wrap items-center gap-1.5">
                    <span className="mr-1 text-[11px] text-content-faint">插入</span>
                    {(appInfo?.jvm_placeholders ?? []).map((name) => (
                      <button
                        key={name}
                        title={`Insert {{${name}}} at the end`}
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
                  ? "Basalt 将使用的内容。上方固定的运行时会原样使用。"
                  : "Basalt 将使用的内容。自动检测时按版本选择运行时。"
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
                      classpath, natives path and main class are added here by Basalt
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
                    building preview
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
              <div className="mb-2 flex items-end justify-between gap-4">
                <div>
                  <div className="text-[11px] font-medium text-content-muted">最小值</div>
                  <div className="mt-1 flex items-center gap-1.5">
                    <input
                      type="number"
                      value={draft.min_memory_mb}
                      onChange={(e) => set({ min_memory_mb: parseNum(e.target.value, 512) })}
                      className={cn(inputCls, numberCls)}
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
                      onChange={(e) => set({ max_memory_mb: parseNum(e.target.value, 2048) })}
                      className={cn(inputCls, numberCls)}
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
                  onChange={(low, high) =>
                    set({ min_memory_mb: low, max_memory_mb: high })
                  }
                />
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
            description="Commands Basalt runs for you. Placeholders like {{instance_name}} and {{game_dir}} work here."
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
                placeholder="notify-send 'Minecraft closed'"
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
                    title={`Remove ${entry.key || "variable"}`}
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
                Add variable
              </button>
            </div>
          </Section>
          </div>
        )}

        {tab === "servers" && (
          <div className="gap-6 [column-fill:balance] lg:columns-2">
          <Section
            title="内存"
            description="除非服务器单独设置，否则对所有服务器生效。"
          >
            <div className="px-5 py-5">
              <div className="mb-2 flex items-end justify-between gap-4">
                <div>
                  <div className="text-[11px] font-medium text-content-muted">最小值</div>
                  <div className="mt-1 flex items-center gap-1.5">
                    <input
                      type="number"
                      value={draft.server_min_memory_mb}
                      onChange={(e) =>
                        set({ server_min_memory_mb: parseNum(e.target.value, 512) })
                      }
                      className={cn(inputCls, numberCls)}
                    />
                    <span className="text-xs text-content-faint">MB</span>
                  </div>
                </div>
                <div className="text-right">
                  <div className="text-[11px] font-medium text-content-muted">最大值</div>
                  <div className="mt-1 flex items-center gap-1.5">
                    <input
                      type="number"
                      value={draft.server_max_memory_mb}
                      onChange={(e) =>
                        set({ server_max_memory_mb: parseNum(e.target.value, 4096) })
                      }
                      className={cn(inputCls, numberCls)}
                    />
                    <span className="text-xs text-content-faint">MB</span>
                  </div>
                </div>
              </div>

              <div className="px-1 pt-3">
                <MemoryRange
                  min={draft.server_min_memory_mb}
                  max={draft.server_max_memory_mb}
                  ceiling={Math.max(4096, stats?.total_memory_mb ?? 16384)}
                  available={stats?.available_memory_mb}
                  onChange={(low, high) =>
                    set({ server_min_memory_mb: low, server_max_memory_mb: high })
                  }
                />
              </div>

              <div className="mt-4 border-t border-border-soft pt-3 text-[11px] text-content-faint">
                A server holds this whether anyone is online or not, so leave room for the game
                you play on the same machine.
              </div>
            </div>
          </Section>

          <Section
            title="Java 参数"
            description="所有服务器的基础参数。实例参数不会应用于服务器。"
          >
            <Row label="参数" hint="{{min_ram}} and {{max_ram}} are filled in" stacked>
              <textarea
                value={draft.server_jvm_args}
                onChange={(e) => set({ server_jvm_args: e.target.value })}
                rows={3}
                spellCheck={false}
                placeholder="-Xms{{min_ram}}M -Xmx{{max_ram}}M"
                className={cn(inputCls, "w-full resize-y font-mono text-xs")}
              />
            </Row>
            <Row label="Aikar 参数" hint="公开服务器的常用调优" stacked>
              <button
                onClick={() => set({ server_jvm_args: AIKAR_FLAGS })}
                className={chipCls}
              >
                Use them
              </button>
            </Row>
          </Section>

          <Section title="关闭中" description="运行中的服务器如何处理。">
            <Row label="Basalt 关闭时" stacked>
              <div className="w-full">
                <Select
                  value={SHUTDOWN_LABELS[draft.server_shutdown]}
                  options={[SHUTDOWN_ASK, SHUTDOWN_STOP, SHUTDOWN_LEAVE]}
                  onChange={(choice) =>
                    set({
                      server_shutdown:
                        choice === SHUTDOWN_STOP
                          ? "stop"
                          : choice === SHUTDOWN_LEAVE
                            ? "leave"
                            : "ask",
                    })
                  }
                />
              </div>
            </Row>
            <Row
              label="强制结束前等待"
              hint="停止后服务器保存世界的时间（秒）"
            >
              <input
                type="number"
                min={5}
                max={600}
                value={draft.server_stop_timeout_secs}
                onChange={(e) => set({ server_stop_timeout_secs: parseNum(e.target.value, 60) })}
                className={cn(inputCls, numberCls)}
              />
            </Row>
            {draft.server_shutdown === "leave" && (
              <Row
                label="保持运行"
                hint="Basalt 会在下次启动时重新连接，但在此之前控制台无法接受命令，需从 Basalt 重启服务器"
                stacked
              />
            )}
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
              hint={draft.curseforge_api_key ? "key set" : "not set, CurseForge search disabled"}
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
          <Section
            title="Discord"
            description="实例运行时在 Discord 状态中显示你正在游玩的内容。Discord 未打开时不会离开本机。"
          >
            <div className="flex flex-col gap-6 px-4 py-4 lg:flex-row lg:items-start">
              <DiscordPreview
                enabled={draft.discord_rpc && discordReady}
                showVersion={draft.discord_rpc_show_version}
                showStreak={draft.discord_rpc_show_streak}
                showLogo={draft.discord_rpc_show_logo}
              />
              <div className="min-w-0 flex-1">
                <label className="flex items-center justify-between gap-4 pb-3">
                  <span className="text-sm font-medium text-content">
                    Show what I am playing
                  </span>
                  <Toggle
                    label="显示正在游玩的内容"
                    checked={draft.discord_rpc}
                    onChange={(discord_rpc) => set({ discord_rpc })}
                  />
                </label>

                <div
                  className={cn(
                    "space-y-2.5 border-t border-border-soft py-3 pl-4 transition-opacity",
                    !draft.discord_rpc && "opacity-50",
                  )}
                >
                  {DISCORD_LINES.map((line) => (
                    <label key={line.key} className="flex items-center justify-between gap-4">
                      <span className="text-[13px] text-content-muted">{line.label}</span>
                      <Toggle
                        label={line.label}
                        checked={draft[line.key]}
                        onChange={(value) => set({ [line.key]: value })}
                        disabled={!draft.discord_rpc}
                      />
                    </label>
                  ))}
                </div>

                <div className="border-t border-border-soft pt-3">
                  <div className="text-[13px] text-content-muted">应用 ID</div>
                  <div className="mt-2 flex items-center gap-2">
                    <input
                      value={draft.discord_app_id}
                      onChange={(e) => set({ discord_app_id: e.target.value })}
                      placeholder="留空则使用本版本内置的版本"
                      className={cn(inputCls, "min-w-0 flex-1")}
                    />
                    <button
                      onClick={() => openUrl("https://discord.com/developers/applications")}
                      title="Discord 开发者门户"
                      className="grid size-9 shrink-0 place-items-center rounded-lg border border-border bg-surface-2 text-content-faint transition-colors hover:bg-surface-3 hover:text-content"
                    >
                      <KeyRound className="size-4" />
                    </button>
                    <button
                      onClick={async () => {
                        setReconnecting(true);
                        try {
                          await api.reconnectDiscord();
                          toast.success("已连接 Discord");
                        } catch (error) {
                          toast.error("Discord 拒绝连接", {
                            description: String(error),
                          });
                        } finally {
                          setReconnecting(false);
                        }
                      }}
                      disabled={!draft.discord_rpc || !discordReady || reconnecting}
                      className={cn(actionCls, "disabled:cursor-not-allowed disabled:opacity-50")}
                    >
                      {reconnecting ? (
                        <Loader2 className="size-3.5 animate-spin" />
                      ) : (
                        <RefreshCw className="size-3.5" />
                      )}
                      Reconnect
                    </button>
                  </div>
                  {!discordReady && (
                    <p className="mt-2 text-[12px] text-warn">
                      Discord shows nothing until an application id is set.
                    </p>
                  )}
                </div>
              </div>
            </div>
          </Section>
          </div>
        )}

        {tab === "network" && (
          <div className="gap-6 [column-fill:balance] lg:columns-2">
          <Section
            title="代理"
            description="代理 Basalt 发出的所有请求。游戏本身不受影响。"
          >
            <Row label="模式" hint="系统跟随环境变量">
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
                    ? `Reached Modrinth in ${probe.millis} ms${probe.via_proxy ? " through the proxy" : ""}`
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
                    {probe.ok ? "Reachable" : "无响应"}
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
                Test connection
              </button>
            </Row>
          </Section>

          <Section
            title="请求"
            description="Basalt 对缓慢或不稳定的服务器的容忍度。"
          >
            <Row label="超时" hint="单个请求的最长耗时">
              <input
                type="number"
                value={draft.request_timeout_secs}
                onChange={(e) => set({ request_timeout_secs: parseNum(e.target.value, 45) })}
                className={cn(inputCls, numberCls)}
              />
              <span className="text-xs text-content-faint">sec</span>
            </Row>
            <Row label="重试次数" hint="放弃下载前的重试次数">
              <input
                type="number"
                value={draft.max_retries}
                onChange={(e) => set({ max_retries: parseNum(e.target.value, 4) })}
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
            title="服务器控制台"
            description="运行中的服务器在此报告状态。"
          >
            <Row label="布局" hint={CONSOLE_LAYOUTS[draft.server_console_layout].hint} stacked>
              <div className="flex w-full gap-1.5">
                {(Object.keys(CONSOLE_LAYOUTS) as ServerConsoleLayout[]).map((id) => (
                  <button
                    key={id}
                    onClick={() => set({ server_console_layout: id })}
                    aria-pressed={draft.server_console_layout === id}
                    className={cn(
                      "flex-1 rounded-lg border px-3 py-2 text-xs font-medium transition-colors",
                      draft.server_console_layout === id
                        ? "border-(--accent) bg-[color-mix(in_srgb,var(--accent)_15%,transparent)] text-content"
                        : "border-border bg-surface-2 text-content-muted hover:bg-surface-3 hover:text-content",
                    )}
                  >
                    {CONSOLE_LAYOUTS[id].label}
                  </button>
                ))}
              </div>
            </Row>
          </Section>
          <Section
            title="强调色"
            description="Basalt 用于按钮、高亮和进度的颜色。"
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
            description="Basalt 用于表示成功、需要注意或失败的颜色。"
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

          <Section title="行为" description="Basalt 在使用过程中的行为。">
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
              hint="启动时隐藏 Basalt，最后一个实例关闭后恢复显示"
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
            description="Basalt 安装时的下载强度。"
          >
            <Row label="并发下载数" hint="安装时并行下载的文件数">
              <input
                type="number"
                value={draft.concurrent_downloads}
                onChange={(e) =>
                  set({ concurrent_downloads: parseNum(e.target.value, 16) })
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
                  ? `overridden by BASALT_LOG=${logConfig.env_override}`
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
            <Row label="日志文件" hint={logConfig?.file ?? "resolving"} stacked>
              <button onClick={() => setView("logs")} className={actionCls}>
                <ScrollText className="size-3.5" />
                View logs
              </button>
              <button
                onClick={() => logConfig && openFolder(logConfig.directory)}
                className={actionCls}
              >
                <FolderOpen className="size-3.5" />
                Open folder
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
                  Data directory
                </p>
                <p className="selectable mt-0.5 break-all font-mono text-[11px] text-content-muted">
                  {appInfo?.data_dir ?? "resolving"}
                </p>
              </div>
              <button
                onClick={() => appInfo && openFolder(appInfo.data_dir)}
                className={actionCls}
              >
                <FolderOpen className="size-3.5" />
                Open folder
              </button>
              <span className="h-6 w-px shrink-0 bg-border-soft" />
              <button
                onClick={() => setResetting(true)}
                title="删除所有实例及其世界、账户、皮肤和全部设置，然后重启进入设置"
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg px-3 py-2 text-xs font-medium text-content-faint transition-colors hover:bg-danger/10 hover:text-danger"
              >
                <TriangleAlert className="size-3.5" />
                Reset Basalt
              </button>
            </div>
          </div>
        )}

      <MigrateModal open={migrateOpen} onClose={() => setMigrateOpen(false)} />

      <ConfirmDialog
        open={resetting}
        title="重置 Basalt？"
        description="所有实例及其世界、模组和配置都会清除，账户、皮肤和设置也会一并删除。Basalt 将重启并进入初次设置。"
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
              Also remove downloaded game files
            </span>
            <span className="block text-[11px] text-content-faint">
              Versions, libraries, assets and Java runtimes are fetched again on the next launch
            </span>
          </span>
        </button>
      </ConfirmDialog>
      </div>
    </div>
  );
}
