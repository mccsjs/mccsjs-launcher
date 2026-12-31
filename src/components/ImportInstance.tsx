import { useEffect, useState } from "react";
import { Boxes, Loader2, TriangleAlert } from "lucide-react";
import { toast } from "sonner";

import { api } from "../lib/api";
import { cn } from "../lib/cn";
import { formatBytes } from "../lib/format";
import { LOADERS } from "../lib/loader";
import type { DropInstance, ImportMode } from "../lib/types";
import { useStore } from "../store";
import { Modal, ModalFooter, ModalHeader } from "./Modal";

function Detail({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <div className="text-[10px] font-semibold uppercase tracking-wide text-content-faint">
        {label}
      </div>
      <div className="truncate text-[13px] text-content">{value}</div>
    </div>
  );
}

export function ImportInstance({
  source,
  onClose,
}: {
  source: DropInstance | null;
  onClose: () => void;
}) {
  const refreshInstances = useStore((s) => s.refreshInstances);
  const openInstance = useStore((s) => s.openInstance);

  const [name, setName] = useState("");
  const [mode, setMode] = useState<ImportMode>("copy");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!source) return;
    setName(source.name);
    setMode("copy");
    setError(null);
  }, [source]);

  const submit = async () => {
    if (!source || busy) return;
    setBusy(true);
    setError(null);
    try {
      const instance = await api.importDroppedInstance(
        source.source,
        name.trim() || null,
        source.archive ? "copy" : mode,
      );
      await refreshInstances();
      onClose();
      toast.success(`已导入实例「${instance.name}」`);
      openInstance(instance.id);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy(false);
    }
  };

  const loaderLabel = source?.loader
    ? (LOADERS.find((entry) => entry.id === source.loader)?.label ?? source.loader)
    : "Vanilla";

  return (
    <Modal
      open={!!source}
      onClose={onClose}
      size="wide"
      className="h-[min(560px,calc(100vh-48px))]"
      dismissable={!busy}
      labelledBy="import-instance-title"
    >
      <ModalHeader
        id="import-instance-title"
        title="导入实例"
        subtitle={source?.name}
        icon={
          <div className="grid size-9 place-items-center rounded-xl border border-border-soft bg-surface-2 text-(--accent-ink)">
            <Boxes className="size-4" />
          </div>
        }
        onClose={busy ? undefined : onClose}
      />

      <div className="flex min-h-0 flex-1 flex-col gap-4 px-5 py-4">
        {source && (
          <>
            <div className="rounded-xl border border-border-soft bg-surface-2/60 p-4">
              <div className="grid grid-cols-4 gap-3">
                <Detail label="Minecraft" value={source.version_id || "未知"} />
                <Detail
                  label="加载器"
                  value={
                    source.loader_version
                      ? `${loaderLabel} ${source.loader_version}`
                      : loaderLabel
                  }
                />
                <Detail label="模组" value={`${source.mod_count} 个`} />
                <Detail
                  label="内容"
                  value={`${source.file_count} 个文件 · ${formatBytes(source.total_bytes)}`}
                />
              </div>
            </div>

            <label className="flex flex-col gap-1.5">
              <span className="text-[11px] font-medium text-content-muted">实例名称</span>
              <input
                value={name}
                onChange={(event) => setName(event.target.value)}
                placeholder={source.name}
                className="w-full rounded-lg border border-border bg-void px-3 py-2.5 text-sm text-content outline-none focus:border-(--accent)"
              />
            </label>

            {!source.archive && (
              <div className="flex items-center gap-3">
                <div className="flex shrink-0 items-center gap-1 rounded-lg border border-border-soft bg-surface-2/60 p-0.5">
                  {(["copy", "symlink"] as ImportMode[]).map((value) => (
                    <button
                      key={value}
                      onClick={() => setMode(value)}
                      className={cn(
                        "rounded-md px-2 py-1 text-[11px] font-medium transition-colors",
                        mode === value
                          ? "bg-(--accent)/15 text-(--accent-bright)"
                          : "text-content-faint hover:text-content",
                      )}
                    >
                      {value === "copy" ? "复制" : "链接"}
                    </button>
                  ))}
                </div>
                <span className="text-[11px] text-content-faint">
                  {mode === "copy"
                    ? "独立副本，不改动原文件夹"
                    : "直接使用原文件夹，两边共享内容"}
                </span>
              </div>
            )}

            <div className="min-h-0 flex-1 overflow-y-auto">
              <div className="flex flex-col gap-1.5">
                {source.warnings.map((warning) => (
                  <div
                    key={warning}
                    className="flex gap-2.5 rounded-xl border border-warn/25 bg-warn/[0.07] px-3.5 py-2.5 text-xs text-(--warn-ink)"
                  >
                    <TriangleAlert className="mt-0.5 size-4 shrink-0" />
                    <span className="wrap-break-word">{warning}</span>
                  </div>
                ))}
              </div>
            </div>
          </>
        )}

        {error && (
          <div className="flex shrink-0 gap-2.5 rounded-xl border border-danger/25 bg-danger/[0.07] px-3.5 py-3 text-xs text-(--danger-ink)">
            <TriangleAlert className="mt-0.5 size-4 shrink-0" />
            <span className="wrap-break-word">{error}</span>
          </div>
        )}
      </div>

      <ModalFooter className="justify-between">
        <span className="text-xs text-content-faint">
          {source?.archive
            ? "压缩包会先解压到临时目录，再复制为独立实例。"
            : "导入后游戏本体首次启动时下载。"}
        </span>
        <div className="flex items-center gap-2">
          <button
            onClick={onClose}
            disabled={busy}
            className="rounded-lg px-3 py-2 text-sm font-medium text-content-muted transition-colors hover:text-content disabled:opacity-50"
          >
            取消
          </button>
          <button
            onClick={() => void submit()}
            disabled={busy}
            className={cn(
              "inline-flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-all",
              "[background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))]",
              "disabled:cursor-not-allowed disabled:opacity-45",
            )}
          >
            {busy && <Loader2 className="size-3.5 animate-spin" />}
            导入实例
          </button>
        </div>
      </ModalFooter>
    </Modal>
  );
}
