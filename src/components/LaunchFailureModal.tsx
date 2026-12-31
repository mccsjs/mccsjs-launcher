import { AlertTriangle, Download, Loader2, ScanEye, Sparkles } from "lucide-react";
import { useEffect, useState } from "react";
import { toast } from "sonner";

import { api } from "../lib/api";
import type { AiInsight, Diagnosis } from "../lib/types";
import { useElapsed } from "../lib/useElapsed";
import { useStore } from "../store";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "./Modal";

export function LaunchFailureModal() {
  const launchError = useStore((s) => s.launchError);
  const dismiss = useStore((s) => s.dismissLaunchError);
  const instances = useStore((s) => s.instances);
  const setView = useStore((s) => s.setView);
  const instance = launchError
    ? instances.find((item) => item.id === launchError.instanceId)
    : undefined;

  const [diagnosis, setDiagnosis] = useState<Diagnosis | null>(null);
  const [ai, setAi] = useState<AiInsight | null>(null);
  const [aiBusy, setAiBusy] = useState(false);
  const elapsed = useElapsed(aiBusy);

  const record = launchError?.recordId ?? null;
  const message = launchError?.message ?? null;

  useEffect(() => {
    setAi(null);
    setDiagnosis(null);
    if (!instance || !launchError) return;
    let live = true;
    api
      .diagnosePrimary(instance.id, message, record)
      .then((one) => live && setDiagnosis(one))
      .catch(() => live && setDiagnosis(null));
    return () => {
      live = false;
    };
  }, [instance, launchError, message, record]);

  const runAi = async () => {
    if (!instance || aiBusy) return;
    setAiBusy(true);
    setAi(null);
    try {
      setAi(await api.diagnoseWithAi(instance.id, { record, text: message }));
    } catch (cause) {
      toast.error("AI 分析失败", { description: String(cause) });
    } finally {
      setAiBusy(false);
    }
  };

  return (
    <Modal open={!!launchError} onClose={dismiss} size="lg" labelledBy="launch-failure-title">
      <ModalHeader
        title={<span id="launch-failure-title">启动失败</span>}
        subtitle={instance?.name}
        icon={<AlertTriangle className="size-5 text-(--danger-ink)" />}
        onClose={dismiss}
      />
      <ModalBody className="flex max-h-[60vh] flex-col gap-3 overflow-y-auto">
        <pre className="shrink-0 whitespace-pre-wrap break-all rounded-xl border border-border-soft bg-surface-2/60 px-3.5 py-2.5 font-mono text-xs text-content-muted">
          {message}
        </pre>

        {diagnosis && (
          <div className="shrink-0 rounded-xl border border-warn/25 bg-warn/5 px-3.5 py-3">
            <div className="flex items-start gap-2.5">
              <AlertTriangle className="mt-0.5 size-4 shrink-0 text-(--warn-ink)" aria-hidden />
              <div className="min-w-0 flex-1">
                <p className="text-[13px] font-semibold text-content">{diagnosis.title}</p>
                <p className="mt-0.5 text-[11px] leading-relaxed text-content-muted">
                  {diagnosis.detail}
                </p>
                {diagnosis.evidence && (
                  <p className="mt-1.5 break-all font-mono text-[10px] whitespace-pre-wrap text-content-faint">
                    {diagnosis.evidence}
                  </p>
                )}
              </div>
            </div>
          </div>
        )}

        <div className="shrink-0 rounded-xl border border-border-soft bg-surface-2/50 px-3.5 py-3">
          <div className="flex items-center gap-2">
            <Sparkles className="size-3.5 shrink-0 text-accent" aria-hidden />
            <span className="text-[12px] font-semibold text-content">AI 深度分析</span>
            <button
              onClick={() => void runAi()}
              disabled={aiBusy || !instance}
              className="ml-auto inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-border bg-surface-2 px-2.5 py-1 text-[11px] font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-50"
            >
              {aiBusy ? (
                <Loader2 className="size-3.5 animate-spin" />
              ) : (
                <ScanEye className="size-3.5" />
              )}
              {aiBusy ? "分析中…" : ai ? "重新分析" : "开始分析"}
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

          {ai && (
            <div className="mt-3 flex flex-col gap-3">
              <div>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[10px] font-semibold uppercase tracking-wide text-content-faint">
                    可能的问题
                  </span>
                  {ai.confidence !== null && (
                    <span className="font-mono text-[10px] text-content-faint">
                      可信度 {Math.round(ai.confidence * 100)}%
                    </span>
                  )}
                </div>
                <p className="mt-1 text-[13px] font-medium leading-snug text-content">
                  {ai.root_cause}
                </p>
              </div>

              {ai.steps.length > 0 && (
                <div className="rounded-lg border border-border-soft bg-surface/70 px-2.5 py-2">
                  <p className="text-[10px] font-semibold uppercase tracking-wide text-content-faint">
                    建议步骤
                  </p>
                  <ol className="mt-1 flex list-decimal flex-col gap-1 pl-4">
                    {ai.steps.map((step, index) => (
                      <li key={index} className="text-[11px] leading-relaxed text-content-muted">
                        {step}
                      </li>
                    ))}
                  </ol>
                </div>
              )}

              {ai.evidence.length > 0 && (
                <div className="rounded-lg border border-border-soft bg-surface/70 px-2.5 py-2">
                  <p className="text-[10px] font-semibold uppercase tracking-wide text-content-faint">
                    参考证据
                  </p>
                  <div className="mt-1 flex flex-wrap gap-1.5">
                    {ai.evidence.map((item, index) => (
                      <span
                        key={index}
                        className="break-all rounded border border-border bg-surface-3 px-1.5 py-0.5 font-mono text-[10px] text-content-muted"
                      >
                        {item}
                      </span>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      </ModalBody>
      <ModalFooter>
        <button
          onClick={dismiss}
          className="rounded-lg px-3 py-2 text-sm font-medium text-content-muted transition-colors hover:text-content"
        >
          关闭
        </button>
        <button
          onClick={() => {
            dismiss();
            setView("logs");
          }}
          className="inline-flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-all [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))]"
        >
          <Download className="size-4" />
          查看日志
        </button>
      </ModalFooter>
    </Modal>
  );
}
