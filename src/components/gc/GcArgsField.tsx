import { useEffect, useState } from "react";
import { Check, Copy, ExternalLink, Sparkles, X } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";

import { api } from "../../lib/api";
import { cn } from "../../lib/cn";
import {
  applyGcPreset,
  detectGcPreset,
  GC_PRESETS,
  presetTitle,
  splitGcPreset,
  type GcPreset,
} from "../../lib/gc";
import type { GcLaunchReport, GcPreview } from "../../lib/types";
import { Modal, ModalBody, ModalHeader } from "../Modal";

export function GcArgsField({
  value,
  onChange,
  instanceId = null,
  rows = 4,
  placeholder,
  className,
}: {
  value: string;
  onChange: (value: string) => void;
  instanceId?: string | null;
  rows?: number;
  placeholder?: string;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const [preview, setPreview] = useState<GcPreview | null>(null);
  const [report, setReport] = useState<GcLaunchReport | null>(null);
  const [copied, setCopied] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let live = true;
    api
      .getGcPreview(instanceId)
      .then((next) => live && setPreview(next))
      .catch(() => live && setPreview(null));
    api
      .getLastGcReport()
      .then((next) => live && setReport(next))
      .catch(() => live && setReport(null));
    return () => {
      live = false;
    };
  }, [open, instanceId]);

  const detected = detectGcPreset(value);
  const rest = splitGcPreset(value).rest;

  const displayArgs = (preset: GcPreset) =>
    preset.id === "auto" && preview
      ? preview.resolved_args.join(" ")
      : preset.args.join(" ");

  const copy = (preset: GcPreset) => {
    void navigator.clipboard.writeText(displayArgs(preset)).then(() => {
      setCopied(preset.id);
      window.setTimeout(() => setCopied((id) => (id === preset.id ? null : id)), 1500);
    });
  };

  const updateRest = (next: string) => {
    onChange(
      detected
        ? [...detected.args, next.trim()].filter(Boolean).join(" ")
        : next,
    );
  };

  return (
    <div className="w-full">
      <div className="mb-2 flex flex-wrap items-center gap-1.5">
        {detected && (
          <span className="inline-flex items-center gap-1 rounded-md border border-(--accent)/40 bg-(--accent)/10 px-2 py-1 text-[10px] font-medium text-(--accent-bright)">
            {detected.title}
            <button
              type="button"
              aria-label="移除 GC 预设"
              onClick={() => onChange(applyGcPreset(value, null))}
              className="rounded p-0.5 transition-colors hover:bg-(--accent)/20"
            >
              <X className="size-3" />
            </button>
          </span>
        )}
        <button
          type="button"
          onClick={() => setOpen(true)}
          className="inline-flex items-center gap-1 rounded-md border border-border-soft bg-surface-2 px-2 py-1 text-[10px] font-medium text-content-muted transition-colors hover:border-border hover:bg-surface-3 hover:text-content"
        >
          <Sparkles className="size-3" />
          GC 预设
        </button>
      </div>

      <textarea
        value={rest}
        onChange={(event) => updateRest(event.target.value)}
        rows={rows}
        spellCheck={false}
        placeholder={placeholder}
        className={className}
      />

      <Modal open={open} onClose={() => setOpen(false)} size="lg" labelledBy="gc-preset-title">
        <ModalHeader
          id="gc-preset-title"
          title="GC 预设"
          subtitle="选择垃圾回收策略；自动模式会按实例环境解析并验证"
          onClose={() => setOpen(false)}
        />
        <ModalBody className="flex flex-col gap-3">
          {preview && (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg border border-border-soft bg-surface-2/60 px-3 py-2 text-[11px] text-content-faint">
              <span>Java {preview.context.java_major ?? "未知"}</span>
              <span>分配 {(preview.context.allocated_mb / 1024).toFixed(1)} GB</span>
              <span>
                {preview.context.physical_cores} 核 / {preview.context.logical_processors} 线程
              </span>
              <span>{preview.context.mod_count} 个模组</span>
            </div>
          )}

          {GC_PRESETS.map((preset) => {
            const active = detected?.id === preset.id;
            const args = displayArgs(preset);
            return (
              <div
                key={preset.id}
                className={cn(
                  "rounded-xl border px-3.5 py-3",
                  active
                    ? "border-(--accent)/50 bg-(--accent)/8"
                    : "border-border-soft bg-surface-2/50",
                )}
              >
                <div className="flex items-start gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span className="text-sm font-semibold text-content">{preset.title}</span>
                      {active && (
                        <span className="rounded bg-(--accent)/15 px-1.5 py-0.5 text-[9px] font-semibold text-(--accent-bright)">
                          已应用
                        </span>
                      )}
                    </div>
                    <button
                      type="button"
                      onClick={() => void openUrl(preset.link)}
                      className="mt-0.5 inline-flex items-start gap-1 text-left text-[11px] text-content-muted transition-colors hover:text-(--accent-bright)"
                    >
                      {preset.description}
                      <ExternalLink className="mt-0.5 size-3 shrink-0" />
                    </button>

                    {preset.id === "auto" && preview && (
                      <div className="mt-1.5 text-[11px] text-(--accent-bright)">
                        自动解析：{presetTitle(preview.resolved)}
                      </div>
                    )}
                    {preset.id === "auto" && preview && (
                      <div className="mt-0.5 text-[10px] text-content-faint">
                        {preview.reason_chain.join(" → ")}
                      </div>
                    )}

                    <div className="mt-1.5 flex items-start gap-2">
                      <code className="min-w-0 flex-1 break-all rounded bg-void/60 px-2 py-1 font-mono text-[10px] text-content-muted">
                        {args}
                      </code>
                      <button
                        type="button"
                        aria-label="复制参数"
                        onClick={() => copy(preset)}
                        className="grid size-6 shrink-0 place-items-center rounded text-content-faint transition-colors hover:bg-surface-3 hover:text-content"
                      >
                        {copied === preset.id ? (
                          <Check className="size-3 text-(--ok-ink)" />
                        ) : (
                          <Copy className="size-3" />
                        )}
                      </button>
                    </div>
                  </div>

                  <button
                    type="button"
                    disabled={active}
                    onClick={() => onChange(applyGcPreset(value, preset.id))}
                    className={cn(
                      "h-7 shrink-0 rounded-md px-2.5 text-[11px] font-semibold transition-colors",
                      active
                        ? "cursor-default bg-(--accent)/15 text-(--accent-bright)"
                        : "bg-surface-3 text-content-muted hover:bg-surface-2 hover:text-content",
                    )}
                  >
                    {active ? "已应用" : "使用"}
                  </button>
                </div>
              </div>
            );
          })}

          {report && (
            <div className="rounded-xl border border-border-soft bg-surface-2/40 px-3.5 py-3">
              <div className="text-xs font-medium text-content">上次启动</div>
              <div className="mt-0.5 text-[11px] text-content-muted">
                实际使用 {presetTitle(report.chosen_strategy)}
                {report.pruned_args.length > 0 &&
                  ` · 裁剪 ${report.pruned_args.length} 个不支持的参数`}
              </div>
              {report.fell_back && (
                <div className="mt-1 text-[10px] text-(--warn-ink)">
                  已回退：{presetTitle(report.preferred_strategy)} →{" "}
                  {presetTitle(report.chosen_strategy)}
                </div>
              )}
              {report.pruned_args.length > 0 && (
                <div className="mt-1 break-all font-mono text-[10px] text-content-faint">
                  裁剪：{report.pruned_args.join(" ")}
                </div>
              )}
            </div>
          )}
        </ModalBody>
      </Modal>
    </div>
  );
}
