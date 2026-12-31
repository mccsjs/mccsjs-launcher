import { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Clock,
  Coffee,
  Download,
  ExternalLink,
  Gamepad2,
  Loader2,
  Package,
  Plus,
  Puzzle,
  RefreshCw,
  Search,
  Trash2,
  TriangleAlert,
  Wrench,
  X,
} from "lucide-react";

import { api } from "../lib/api";
import { cn } from "../lib/cn";
import { classifyFailure, localizeError } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { formatDateTime, formatDateTimeSeconds } from "../lib/time";
import type { Task, TaskState } from "../lib/types";
import { stageLabel, taskFraction, useTasks } from "../lib/useTasks";
import { toast } from "sonner";
import { useStore } from "../store";
import { EmptyState } from "../components/ui";
import { Select } from "../components/Select";

type Group = "game" | "modpack" | "loader" | "java" | "content" | "other";

const KIND_META: Record<string, { group: Group; label: string }> = {
  game_install: { group: "game", label: "游戏" },
  modpack_install: { group: "modpack", label: "整合包" },
  modpack_upgrade: { group: "modpack", label: "整合包升级" },
  loader_install: { group: "loader", label: "加载器" },
  java_install: { group: "java", label: "Java" },
  content_install: { group: "content", label: "内容" },
  content_update: { group: "content", label: "内容更新" },
  datapack_install: { group: "content", label: "数据包" },
  server_install: { group: "other", label: "服务器" },
  app_update: { group: "other", label: "启动器" },
};

const GROUP_ICON: Record<Group, typeof Download> = {
  game: Gamepad2,
  modpack: Package,
  loader: Wrench,
  java: Coffee,
  content: Puzzle,
  other: Download,
};

const GROUP_OPTIONS: Array<{ value: string; label: string }> = [
  { value: "all", label: "全部类型" },
  { value: "game", label: "游戏" },
  { value: "modpack", label: "整合包" },
  { value: "loader", label: "加载器" },
  { value: "java", label: "Java" },
  { value: "content", label: "内容" },
  { value: "other", label: "其他" },
];

const STATUS_OPTIONS: Array<{ value: string; label: string }> = [
  { value: "all", label: "全部状态" },
  { value: "succeeded", label: "已完成" },
  { value: "failed", label: "失败" },
  { value: "cancelled", label: "已取消" },
  { value: "interrupted", label: "已中断" },
];

const STATUS: Record<TaskState, { label: string; tone: "orange" | "green" | "red" | "gray" }> = {
  running: { label: "进行中", tone: "orange" },
  succeeded: { label: "已完成", tone: "green" },
  failed: { label: "失败", tone: "red" },
  cancelled: { label: "已取消", tone: "gray" },
  interrupted: { label: "已中断", tone: "red" },
};

const TONE_CLASS: Record<string, string> = {
  orange: "bg-warn/15 text-(--warn-ink)",
  green: "bg-ok/15 text-(--ok-ink)",
  red: "bg-danger/15 text-(--danger-ink)",
  gray: "bg-surface-3 text-content-muted",
};

const HISTORY_PAGE = 20;

type Telemetry = { speed: number | null; eta: number | null };

function useTelemetry(): (task: Task) => Telemetry | null {
  const tasks = useStore((s) => s.tasks);
  const tasksRef = useRef(tasks);
  tasksRef.current = tasks;
  const previous = useRef(new Map<string, { at: number; bytes: number }>());
  const [sample, setSample] = useState(new Map<string, Telemetry>());

  useEffect(() => {
    const timer = window.setInterval(() => {
      const now = Date.now();
      const next = new Map<string, Telemetry>();
      for (const task of Object.values(tasksRef.current)) {
        if (task.state !== "running") continue;
        const before = previous.current.get(task.id);
        let speed: number | null = null;
        if (before && now > before.at) {
          const seconds = (now - before.at) / 1000;
          const delta = task.downloaded_bytes - before.bytes;
          if (delta >= 0) speed = delta / seconds;
        }
        previous.current.set(task.id, { at: now, bytes: task.downloaded_bytes });
        const remaining = task.total_bytes - task.downloaded_bytes;
        const eta = speed && speed > 0 && remaining > 0 ? remaining / speed : null;
        next.set(task.id, { speed, eta });
      }
      for (const id of [...previous.current.keys()]) {
        if (!next.has(id)) previous.current.delete(id);
      }
      setSample(next);
    }, 1000);
    return () => window.clearInterval(timer);
  }, []);

  return (task) => (task.state === "running" ? (sample.get(task.id) ?? null) : null);
}

function formatEta(seconds: number): string {
  if (seconds < 60) return `剩余 ${Math.max(1, Math.ceil(seconds))} 秒`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `剩余 ${minutes} 分钟`;
  return `剩余 ${Math.floor(minutes / 60)} 小时 ${minutes % 60} 分`;
}

function Dot() {
  return <span className="text-content-faint/60">·</span>;
}

function Badge({ tone, children }: { tone: string; children: React.ReactNode }) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium",
        TONE_CLASS[tone],
      )}
    >
      <span className="size-1.5 rounded-full bg-current" />
      {children}
    </span>
  );
}

function ProgressBar({
  percent,
  waiting,
  done,
  running,
  label,
}: {
  percent: number;
  waiting: boolean;
  done: boolean;
  running: boolean;
  label: string;
}) {
  return (
    <div className="flex w-full flex-col gap-2">
      <div className="flex items-center justify-between gap-3 text-sm">
        <span className="truncate text-content-muted">{label}</span>
        <span className="flex shrink-0 items-center gap-1.5 text-content-faint">
          {!waiting && <span className="tabular-nums">{Math.round(percent)}%</span>}
          {done ? (
            <Check className="size-4 text-(--ok-ink)" />
          ) : running ? (
            <Loader2 className="size-4 animate-spin" />
          ) : null}
        </span>
      </div>
      <div className="flex h-2 w-full overflow-hidden rounded-full bg-surface-3">
        <div
          className={cn(
            "h-full rounded-full transition-[width] duration-200",
            done ? "bg-ok" : "bg-(--accent)",
            waiting && "w-1/3 animate-pulse",
          )}
          style={waiting ? undefined : { width: `${Math.min(100, Math.max(0, percent))}%` }}
        />
      </div>
    </div>
  );
}

function ActionButton({
  onClick,
  disabled,
  tone,
  quiet,
  children,
}: {
  onClick?: () => void;
  disabled?: boolean;
  tone?: "danger";
  quiet?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className={cn(
        "inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-50",
        quiet
          ? "text-content-faint hover:bg-surface-3 hover:text-content"
          : tone === "danger"
            ? "border border-danger/40 text-(--danger-ink) hover:bg-danger/10"
            : "border border-border bg-surface-2 text-content-muted hover:bg-surface-3 hover:text-content",
      )}
    >
      {children}
    </button>
  );
}

function DownloadCard({
  task,
  onCancel,
  onRetry,
  telemetryFor,
}: {
  task: Task;
  onCancel: (id: string) => void;
  onRetry: (id: string) => void;
  telemetryFor: (task: Task) => Telemetry | null;
}) {
  const instances = useStore((s) => s.instances);
  const openInstance = useStore((s) => s.openInstance);
  const [expanded, setExpanded] = useState(false);

  const meta = KIND_META[task.kind];
  const Icon = GROUP_ICON[meta?.group ?? "other"];
  const status = STATUS[task.state];
  const active = task.state === "running";
  const done = task.state === "succeeded";
  const cancellable = active && !task.id.startsWith("optimistic:");
  const canRetry =
    Boolean(task.retryable) && (task.state === "failed" || task.state === "interrupted");
  const instance = task.instance_id
    ? instances.find((item) => item.id === task.instance_id)
    : undefined;
  const telemetry = telemetryFor(task);
  const fraction = taskFraction(task);

  const percent = done ? 100 : active ? Math.min(99, Math.max(0, (fraction ?? 0) * 100)) : 0;
  const waiting = active && fraction == null;
  const progressLabel = done
    ? "已完成"
    : task.total_bytes > 0
      ? `${formatBytes(task.downloaded_bytes)} / ${formatBytes(task.total_bytes)}`
      : task.total > 0
        ? `${task.completed} / ${task.total}`
        : stageLabel(task.stage);

  const showProgress = active || done;
  const timeAt = task.finished_at ?? task.started_at;

  const details = [
    { label: "任务 ID", value: task.id },
    ...(task.instance_id ? [{ label: "实例 ID", value: task.instance_id }] : []),
    { label: "阶段", value: stageLabel(task.stage) },
    { label: "开始", value: formatDateTimeSeconds(task.started_at * 1000) },
    ...(task.finished_at
      ? [{ label: "结束", value: formatDateTimeSeconds(task.finished_at * 1000) }]
      : []),
    ...(task.retries > 0 ? [{ label: "重试", value: `${task.retries} 次` }] : []),
  ];

  return (
    <div className="rounded-2xl border border-border-soft bg-surface-2/60 p-4">
      <div className="flex flex-wrap items-center gap-4">
        {task.icon_url ? (
          <img
            src={task.icon_url}
            alt=""
            draggable={false}
            className="size-12 shrink-0 rounded-xl bg-surface-3 object-cover"
          />
        ) : (
          <div className="grid size-12 shrink-0 place-items-center rounded-xl bg-(--accent-glow) text-(--accent-bright)">
            <Icon className="size-5" />
          </div>
        )}

        <div className="min-w-48 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="m-0 truncate font-display text-lg font-semibold text-content">
              {task.title}
            </h2>
            <span className="inline-flex items-center gap-1 rounded-md bg-surface-3 px-1.5 py-0.5 text-[11px] text-content-muted">
              <Icon className="size-3" />
              {meta?.label ?? "任务"}
            </span>
            <Badge tone={status.tone}>{status.label}</Badge>
            {task.instance_id && !instance && (
              <span className="inline-flex items-center rounded-full bg-surface-3 px-2 py-0.5 text-[11px] text-content-faint">
                实例已删除
              </span>
            )}
          </div>

          <div className="mt-1 flex flex-wrap items-center gap-2 text-sm text-content-faint">
            <span>{stageLabel(task.stage)}</span>
            <Dot />
            <span>{formatDateTime(timeAt * 1000)}</span>
            {instance && (
              <>
                <Dot />
                <span>实例：{instance.name}</span>
              </>
            )}
          </div>

          {active && (
            <div className="mt-1 flex flex-wrap items-center gap-2 text-sm text-content-faint">
              {telemetry?.speed != null && telemetry.speed > 0 && (
                <span className="tabular-nums">速度 {formatBytes(telemetry.speed)}/s</span>
              )}
              {telemetry?.eta != null && (
                <>
                  <Dot />
                  <span>{formatEta(telemetry.eta)}</span>
                </>
              )}
              {task.retries > 0 && (
                <>
                  <Dot />
                  <span className="text-(--warn-ink)">已重试 {task.retries} 次</span>
                </>
              )}
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {cancellable && (
            <ActionButton tone="danger" onClick={() => onCancel(task.id)}>
              <X className="size-3.5" />
              取消
            </ActionButton>
          )}
          {canRetry && (
            <ActionButton onClick={() => onRetry(task.id)}>
              <RefreshCw className="size-3.5" />
              重试
            </ActionButton>
          )}
          {instance && (
            <ActionButton onClick={() => openInstance(instance.id)}>
              <ExternalLink className="size-3.5" />
              打开实例
            </ActionButton>
          )}
          <ActionButton quiet onClick={() => setExpanded((value) => !value)}>
            {expanded ? "收起" : "详情"}
          </ActionButton>
        </div>
      </div>

      {showProgress && (
        <div className="mt-3">
          <ProgressBar
            percent={percent}
            waiting={waiting}
            done={done}
            running={active && !waiting}
            label={progressLabel}
          />
        </div>
      )}

      {expanded && (
        <div className="mt-4 border-t border-border-soft pt-4">
          <dl className="m-0 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-2 text-sm">
            {details.map((item) => (
              <div key={item.label} className="contents">
                <dt className="text-content-faint">{item.label}</dt>
                <dd className="m-0 break-all font-mono text-content-muted">{item.value}</dd>
              </div>
            ))}
          </dl>
          {task.retry_note && (
            <div className="mt-3 flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/10 px-3 py-2 text-sm text-(--warn-ink)">
              <TriangleAlert className="mt-0.5 size-4 shrink-0" />
              <span className="break-words">{task.retry_note}</span>
            </div>
          )}
          {task.error && (
            <div className="mt-3 flex items-start gap-2 rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-sm text-(--danger-ink)">
              <TriangleAlert className="mt-0.5 size-4 shrink-0" />
              <div className="min-w-0">
                <p className="whitespace-pre-wrap break-words">{localizeError(task.error)}</p>
                {classifyFailure(task.error) && (
                  <p className="mt-1 text-xs text-content-muted">
                    {classifyFailure(task.error)!.summary}：{classifyFailure(task.error)!.hint}
                  </p>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export function DownloadView() {
  const tasks = useTasks();
  const instances = useStore((s) => s.instances);
  const cancelTask = useStore((s) => s.cancelTask);
  const clearFinished = useStore((s) => s.clearFinishedTasks);
  const startInstanceCreate = useStore((s) => s.startInstanceCreate);

  const [tab, setTab] = useState<"active" | "history">("active");
  const [query, setQuery] = useState("");
  const [group, setGroup] = useState("all");
  const [status, setStatus] = useState("all");
  const telemetryFor = useTelemetry();
  const retry = (taskId: string) => {
    api.retryTask(taskId).catch((error) =>
      toast.error("重试失败", { description: localizeError(String(error)) }),
    );
  };
  const [historyLimit, setHistoryLimit] = useState(HISTORY_PAGE);

  useEffect(() => {
    setHistoryLimit(HISTORY_PAGE);
  }, [tab, query, group, status]);

  const downloads = useMemo(() => tasks.filter((task) => task.kind in KIND_META), [tasks]);
  const active = downloads.filter((task) => task.state === "running");
  const finished = downloads.filter((task) => task.state !== "running").reverse();

  const normalized = query.trim().toLowerCase();
  const matches = (task: Task) => {
    const meta = KIND_META[task.kind];
    if (group !== "all" && meta?.group !== group) return false;
    if (task.state !== "running" && status !== "all" && task.state !== status) return false;
    if (!normalized) return true;
    const instanceName =
      (task.instance_id && instances.find((item) => item.id === task.instance_id)?.name) || "";
    return [task.title, task.subtitle ?? "", instanceName, task.id]
      .join(" ")
      .toLowerCase()
      .includes(normalized);
  };

  const visibleActive = active.filter(matches);
  const visibleFinished = finished.filter(matches);
  const shownFinished = visibleFinished.slice(0, historyLimit);
  const visible = tab === "active" ? visibleActive : shownFinished;
  const filtered = normalized !== "" || group !== "all" || (tab === "history" && status !== "all");

  const tabs = [
    { id: "active" as const, label: "进行中", icon: Download },
    { id: "history" as const, label: "历史", icon: Clock },
  ];

  return (
    <div className="glass-modal m-3 flex min-h-0 flex-1 flex-col overflow-hidden rounded-[24px]">
      <div className="flex flex-wrap items-center justify-between gap-3 px-6 pt-5 pb-3">
        <div
          role="tablist"
          className="flex w-fit select-none items-center rounded-full bg-surface-3 p-1 text-sm font-semibold"
        >
          {tabs.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              role="tab"
              aria-selected={tab === id}
              onClick={() => setTab(id)}
              className={cn(
                "flex items-center gap-2 rounded-full px-4 py-2 transition-colors",
                tab === id
                  ? "bg-surface-4 text-content shadow-sm"
                  : "text-content-faint hover:text-content",
              )}
            >
              <Icon className="size-4" />
              {label}
            </button>
          ))}
        </div>
        <button
          onClick={startInstanceCreate}
          className="inline-flex items-center gap-2 rounded-lg border border-border bg-surface-2 px-3 py-2 text-sm font-medium text-content transition-colors hover:bg-surface-3"
        >
          <Plus className="size-4" />
          新建实例
        </button>
      </div>

      <div className="flex flex-wrap items-center gap-2 px-6 pb-4">
        <div className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-border bg-void px-3 py-2 transition-colors focus-within:border-(--accent)">
          <Search className="size-4 shrink-0 text-content-faint" />
          <input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="搜索下载"
            className="min-w-0 flex-1 bg-transparent text-sm text-content outline-none placeholder:text-content-faint"
          />
          {query && (
            <button
              onClick={() => setQuery("")}
              aria-label="清空搜索"
              className="grid size-4 shrink-0 place-items-center rounded text-content-faint hover:text-content"
            >
              <X className="size-3.5" />
            </button>
          )}
        </div>
        <div className="w-40">
          <Select
            compact
            value={group}
            options={GROUP_OPTIONS.map((option) => option.value)}
            labels={Object.fromEntries(GROUP_OPTIONS.map((option) => [option.value, option.label]))}
            onChange={setGroup}
          />
        </div>
        {tab === "history" && (
          <div className="w-40">
            <Select
              compact
              value={status}
              options={STATUS_OPTIONS.map((option) => option.value)}
              labels={Object.fromEntries(
                STATUS_OPTIONS.map((option) => [option.value, option.label]),
              )}
              onChange={setStatus}
            />
          </div>
        )}
        {tab === "history" && finished.length > 0 && (
          <button
            onClick={() => void clearFinished()}
            className="ml-auto inline-flex items-center gap-2 rounded-lg border border-border bg-surface-2 px-3 py-2 text-sm font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content"
          >
            <Trash2 className="size-4" />
            清除历史
          </button>
        )}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-6">
        {visible.length === 0 ? (
          <div className="flex min-h-[24rem] flex-col">
            <EmptyState
              icon={
                tab === "active" ? <Download className="size-6" /> : <Clock className="size-6" />
              }
              title={
                filtered
                  ? "没有匹配的下载"
                  : tab === "active"
                    ? "暂无进行中的下载"
                    : "暂无下载历史"
              }
              description={
                filtered
                  ? "换个搜索词或筛选条件试试。"
                  : tab === "active"
                    ? "安装游戏、整合包或内容时，下载详情会显示在这里。"
                    : "已完成、失败和取消的下载会记录在这里。"
              }
            />
          </div>
        ) : (
          <div className="flex flex-col gap-3">
            {visible.map((task) => (
              <DownloadCard
                key={task.id}
                task={task}
                onCancel={cancelTask}
                onRetry={retry}
                telemetryFor={telemetryFor}
              />
            ))}
            {tab === "history" && visibleFinished.length > shownFinished.length && (
              <div className="flex justify-center pb-2">
                <ActionButton onClick={() => setHistoryLimit((limit) => limit + HISTORY_PAGE)}>
                  显示更多
                </ActionButton>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
