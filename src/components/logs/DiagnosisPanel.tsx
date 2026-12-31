import { useEffect, useState } from "react";
import { ChevronDown, Download, FolderOpen, Loader2, MemoryStick, Search, Sparkles, Stethoscope, Wrench } from "lucide-react";
import { toast } from "sonner";

import { api } from "../../lib/api";
import { cn } from "../../lib/cn";
import { log } from "../../lib/log";
import { openFolder } from "../../lib/reveal";
import type { AiInsight, Diagnosis, DiagnosisFix, Instance } from "../../lib/types";
import { useElapsed } from "../../lib/useElapsed";
import { useStore } from "../../store";

const CONFIDENCE_LABEL = { high: "高可信", medium: "中可信", low: "低可信" } as const;

const CONFIDENCE_CLASS = {
  high: "border-ok/30 bg-ok/10 text-(--ok-ink)",
  medium: "border-warn/30 bg-warn/10 text-(--warn-ink)",
  low: "border-border bg-surface-2 text-content-faint",
} as const;

const SOURCE_LABEL: Record<string, string> = {
  crash_terminal: "崩溃报告·终止异常",
  crash_cause: "异常链",
  crash_detail: "报告详情",
  hs_err_frame: "hs_err 崩溃帧",
  hs_err_info: "hs_err 信息",
  jvm_stderr: "JVM 输出",
  log_error: "日志错误",
  log_info: "日志",
};

function ConfidenceBadge({ value }: { value: Diagnosis["confidence"] }) {
  return (
    <span
      className={cn(
        "shrink-0 rounded border px-1.5 py-0.5 text-[10px] font-medium",
        CONFIDENCE_CLASS[value],
      )}
    >
      {CONFIDENCE_LABEL[value]}
    </span>
  );
}

function DiagnosisEvidenceView({ entry }: { entry: Diagnosis }) {
  const items = entry.evidence_list ?? [];
  if (items.length > 0) {
    return (
      <div className="mt-2 flex flex-col gap-1.5">
        {items.map((item, index) => (
          <div
            key={`${item.source}-${item.line}-${index}`}
            className="rounded-lg border border-border-soft bg-surface/70 px-2.5 py-1.5"
          >
            <p className="text-[10px] text-content-faint">
              {SOURCE_LABEL[item.source] ?? item.source}
              {item.line > 0 ? ` · 第 ${item.line} 行` : ""}
            </p>
            <p className="mt-0.5 break-all font-mono text-[10px] whitespace-pre-wrap text-content-muted">
              {item.text}
            </p>
          </div>
        ))}
      </div>
    );
  }
  if (!entry.evidence) return null;
  return (
    <p className="mt-2 rounded-lg border border-border-soft bg-surface/70 px-2.5 py-1.5 font-mono text-[10px] whitespace-pre-wrap break-all text-content-faint">
      {entry.evidence}
    </p>
  );
}

function RelatedMods({ mods }: { mods: string[] }) {
  if (!mods || mods.length === 0) return null;
  return (
    <div className="mt-2 flex flex-wrap items-center gap-1.5">
      <span className="text-[10px] text-content-faint">相关模组</span>
      {mods.map((mod) => (
        <span
          key={mod}
          className="rounded border border-(--accent-ink)/25 bg-(--accent)/10 px-1.5 py-0.5 text-[10px] font-medium text-(--accent-ink)"
        >
          {mod}
        </span>
      ))}
    </div>
  );
}

function fixLabel(fix: DiagnosisFix) {
  if (fix === "open_mods_folder") return { label: "打开模组文件夹", icon: FolderOpen };
  if (fix === "reset_jvm_args") return { label: "清空自定义 JVM 参数", icon: Wrench };
  if (typeof fix === "object" && "install_java" in fix)
    return { label: `安装 Java ${fix.install_java.major}`, icon: Download };
  if (typeof fix === "object" && "find_content" in fix)
    return { label: `查找 ${fix.find_content.query}`, icon: Search };
  if (typeof fix === "object" && "raise_memory" in fix)
    return { label: `提升到 ${fix.raise_memory.megabytes} MB`, icon: MemoryStick };
  return null;
}

export function DiagnosisPanel({
  instance,
  logName = null,
  crash = false,
  text = null,
  record = null,
  primaryOnly = false,
}: {
  instance: Instance;
  logName?: string | null;
  crash?: boolean;
  text?: string | null;
  record?: string | null;
  primaryOnly?: boolean;
}) {
  const openDiscover = useStore((s) => s.openDiscover);
  const resetDiscoverBrowse = useStore((s) => s.resetDiscoverBrowse);
  const refreshInstances = useStore((s) => s.refreshInstances);

  const [found, setFound] = useState<Diagnosis[]>([]);
  const [open, setOpen] = useState(true);
  const [busy, setBusy] = useState(false);
  const [ai, setAi] = useState<AiInsight | null>(null);
  const [aiBusy, setAiBusy] = useState(false);
  const elapsed = useElapsed(aiBusy);

  const hasSource = Boolean(logName || record || text);

  const runAi = async () => {
    if (aiBusy || !hasSource) return;
    setAiBusy(true);
    setAi(null);
    try {
      setAi(
        await api.diagnoseWithAi(instance.id, { name: logName, crash, text, record }),
      );
    } catch (cause) {
      toast.error("AI 分析失败", { description: String(cause) });
    } finally {
      setAiBusy(false);
    }
  };

  useEffect(() => {
    let live = true;
    const request = primaryOnly
      ? api.diagnosePrimary(instance.id, text, record).then((one) => (one ? [one] : []))
      : api.diagnoseInstance(instance.id, logName, crash, text, record);
    request
      .then((list) => live && setFound(list))
      .catch(() => live && setFound([]));
    return () => {
      live = false;
    };
  }, [instance.id, logName, crash, text, record, primaryOnly]);

  const apply = async (fix: DiagnosisFix) => {
    if (fix === "open_mods_folder") {
      openFolder(`${instance.dir}/mods`);
      return;
    }
    if (fix === "reset_jvm_args") {
      setBusy(true);
      try {
        await api.updateInstance(
          instance.id,
          instance.name,
          instance.min_memory_mb,
          instance.max_memory_mb,
          instance.java_path,
          instance.loader,
          instance.loader_version,
          instance.version_id,
          "",
          null,
          "",
          null,
          instance.env_vars,
          instance.env_vars_mode,
        );
        toast.success("已清空自定义 JVM 参数", {
          description: "下次启动将使用默认参数。",
        });
        await refreshInstances();
      } catch (cause) {
        log.warn("diagnose", `could not apply the fix: ${String(cause)}`);
        toast.error("操作失败", { description: String(cause) });
      } finally {
        setBusy(false);
      }
      return;
    }
    if (typeof fix !== "object") return;

    if ("find_content" in fix) {
      resetDiscoverBrowse({ query: fix.find_content.query });
      openDiscover("mods", instance.id);
      return;
    }

    setBusy(true);
    try {
      if ("install_java" in fix) {
        await api.installJavaRuntime(fix.install_java.major, instance.id);
        toast.success(`Java ${fix.install_java.major} 已就绪`, {
          description: `${instance.name} 将在下次启动时使用它。`,
        });
      } else if ("raise_memory" in fix) {
        await api.updateInstance(
          instance.id,
          instance.name,
          instance.min_memory_mb,
          fix.raise_memory.megabytes,
          instance.java_path,
          instance.loader,
          instance.loader_version,
          instance.version_id,
          "",
          null,
          instance.jvm_args,
          instance.jvm_args_mode,
          instance.env_vars,
          instance.env_vars_mode,
        );
        toast.success(`${instance.name} 现在可使用 ${fix.raise_memory.megabytes} MB`);
      }
      await refreshInstances();
    } catch (cause) {
      log.warn("diagnose", `could not apply the fix: ${String(cause)}`);
      toast.error("操作失败", { description: String(cause) });
    } finally {
      setBusy(false);
    }
  };

  if (found.length === 0) return null;

  if (primaryOnly) {
    const entry = found[0];
    const action = fixLabel(entry.fix);
    return (
      <div className="flex shrink-0 flex-wrap items-center gap-3 rounded-xl border border-border-soft bg-surface-2/60 px-3.5 py-3">
        <Stethoscope className="size-4 shrink-0 self-start text-(--warn-ink)" aria-hidden />
        <div role="status" className="min-w-40 flex-1 select-text">
          <div className="flex items-center gap-2">
            <p className="text-[13px] font-semibold text-content">{entry.title}</p>
            <ConfidenceBadge value={entry.confidence} />
          </div>
          <p className="mt-0.5 text-[11px] leading-relaxed text-content-muted">{entry.detail}</p>
          <RelatedMods mods={entry.mods} />
          {entry.subjects.length > 0 && (
            <div className="mt-1.5 flex flex-wrap gap-1.5">
              {entry.subjects.map((subject) => (
                <span
                  key={subject}
                  className="rounded border border-border bg-surface-3 px-1.5 py-0.5 font-mono text-[10px] text-content-muted"
                >
                  {subject}
                </span>
              ))}
            </div>
          )}
          <DiagnosisEvidenceView entry={entry} />
        </div>
        {action && (
          <button
            onClick={() => void apply(entry.fix)}
            disabled={busy}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-colors disabled:opacity-50 [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))]"
          >
            <action.icon className="size-3.5" />
            {action.label}
          </button>
        )}
      </div>
    );
  }

  return (
    <div className="shrink-0 border-b border-border-soft bg-surface/60">
      <button
        onClick={() => setOpen((value) => !value)}
        className="flex w-full items-center gap-2 px-4 py-2 text-left"
      >
        <Stethoscope className="size-3.5 shrink-0 text-(--warn-ink)" />
        <span className="text-[11px] font-semibold uppercase tracking-wide text-(--warn-ink)">
          {found.length === 1 ? "可能原因" : `${found.length} 个可能原因`}
        </span>
        <span className="min-w-0 flex-1 truncate text-[11px] text-content-faint">
          {open ? "" : found.map((entry) => entry.title).join(" · ")}
        </span>
        <ChevronDown
          className={cn(
            "size-3.5 shrink-0 text-content-faint transition-transform",
            open && "rotate-180",
          )}
        />
      </button>

      {open && (
        <div className="flex flex-col gap-2 px-4 pb-3">
          {found.map((entry) => {
            const action = fixLabel(entry.fix);
            return (
              <div
                key={entry.id}
                className="rounded-xl border border-border-soft bg-surface-2/50 px-3.5 py-3"
              >
                <div className="flex items-start gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <p className="text-[13px] font-semibold text-content">{entry.title}</p>
                      <ConfidenceBadge value={entry.confidence} />
                    </div>
                    <p className="mt-0.5 text-[11px] leading-relaxed text-content-muted">
                      {entry.detail}
                    </p>
                    <RelatedMods mods={entry.mods} />
                    {entry.subjects.length > 0 && (
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        {entry.subjects.map((subject) => (
                          <span
                            key={subject}
                            className="rounded border border-border bg-surface-3 px-1.5 py-0.5 font-mono text-[10px] text-content-muted"
                          >
                            {subject}
                          </span>
                        ))}
                      </div>
                    )}
                    <DiagnosisEvidenceView entry={entry} />
                  </div>
                  {action && (
                    <button
                      onClick={() => void apply(entry.fix)}
                      disabled={busy}
                      className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 text-[11px] font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-50"
                    >
                      <action.icon className="size-3.5" />
                      {action.label}
                    </button>
                  )}
                </div>
              </div>
            );
          })}

          <div className="rounded-xl border border-border-soft bg-surface-2/50 px-3.5 py-3">
            <div className="flex items-center gap-2">
              <Sparkles className="size-3.5 shrink-0 text-accent" aria-hidden />
              <span className="text-[12px] font-semibold text-content">AI 深度分析</span>
              <button
                onClick={() => void runAi()}
                disabled={aiBusy || !hasSource}
                className="ml-auto inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-border bg-surface-2 px-2.5 py-1 text-[11px] font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-50"
              >
                {aiBusy ? "分析中…" : "开始分析"}
              </button>
            </div>
            {aiBusy && (
              <div className="mt-2.5 flex items-center gap-2 text-[11px] text-content-muted" role="status" aria-live="polite">
                <Loader2 className="size-3 animate-spin" />
                <span>
                  {elapsed < 3
                    ? "正在准备日志…"
                    : elapsed < 10
                      ? "正在等待 AI 分析…"
                      : "网络较慢，仍在等待（约 50 秒后自动停止）…"}
                </span>
                <span className="ml-auto font-mono text-content-faint">{elapsed}s</span>
              </div>
            )}
            {!hasSource && (
              <p className="mt-2 text-[11px] text-content-faint">没有可分析的日志内容。</p>
            )}
            {ai && (
              <div className="mt-2.5 flex flex-col gap-2.5">
                <div>
                  <p className="text-[10px] font-semibold uppercase tracking-wide text-content-faint">可能的问题</p>
                  <p className="mt-0.5 text-[12px] leading-relaxed text-content">{ai.root_cause}</p>
                  {ai.confidence !== null && (
                    <p className="mt-0.5 text-[10px] text-content-faint">
                      可信度 {Math.round(ai.confidence * 100)}%
                    </p>
                  )}
                </div>
                {ai.evidence.length > 0 && (
                  <div>
                    <p className="text-[10px] font-semibold uppercase tracking-wide text-content-faint">参考证据</p>
                    <ul className="mt-1 flex flex-col gap-1">
                      {ai.evidence.map((item, index) => (
                        <li key={index} className="break-all font-mono text-[10px] leading-relaxed text-content-muted">
                          {item}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}
                {ai.steps.length > 0 && (
                  <div>
                    <p className="text-[10px] font-semibold uppercase tracking-wide text-content-faint">建议步骤</p>
                    <ol className="mt-1 flex list-decimal flex-col gap-1 pl-4">
                      {ai.steps.map((step, index) => (
                        <li key={index} className="text-[11px] leading-relaxed text-content-muted">{step}</li>
                      ))}
                    </ol>
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
