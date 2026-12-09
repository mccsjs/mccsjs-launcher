import { Download } from "lucide-react";

import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import { useStore } from "../store";
import { Modal, ModalHeader } from "./Modal";

export function UpdateModal() {
  const pendingUpdate = useStore((s) => s.pendingUpdate);
  const updateProgress = useStore((s) => s.updateProgress);
  const updateDownloading = useStore((s) => s.updateDownloading);

  if (!pendingUpdate) return null;

  const downloading = updateDownloading;
  const downloaded = updateProgress?.downloaded ?? 0;
  const total = updateProgress?.total ?? pendingUpdate.size;
  const percent = total > 0 ? Math.min(100, (downloaded / total) * 100) : 0;

  const download = async () => {
    if (!pendingUpdate) return;
    try {
      const path = await api.downloadAppUpdate(pendingUpdate);
      await api.installAppUpdate(path);
      window.location.reload();
    } catch (cause) {
      useStore.setState({ updateDownloading: false, updateProgress: null });
      console.error("update failed", cause);
    }
  };

  return (
    <Modal
      open
      onClose={downloading ? undefined : () => useStore.setState({ pendingUpdate: null })}
      size="md"
      labelledBy="update-title"
    >
      <ModalHeader
        id="update-title"
        title="发现新版本"
        subtitle={`v${pendingUpdate.version} 可用（当前 v${useStore.getState().appInfo?.version ?? "?"}）`}
        onClose={downloading ? undefined : () => useStore.setState({ pendingUpdate: null })}
      />
      <div className="flex flex-col gap-4 px-5 py-5">
        {pendingUpdate.notes && (
          <p className="whitespace-pre-wrap text-sm text-content-muted">
            {pendingUpdate.notes}
          </p>
        )}
        {pendingUpdate.force_update && (
          <p className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-xs text-danger">
            此版本需要更新。
          </p>
        )}
        {downloading ? (
          <div className="flex flex-col gap-3">
            <div className="flex items-center justify-between text-xs text-content-muted">
              <span>正在下载…</span>
              <span className="tabular-nums">
                {formatBytes(downloaded)} / {formatBytes(total)}
              </span>
            </div>
            <div className="h-2 overflow-hidden rounded-full bg-surface-3">
              <div
                className="h-full rounded-full bg-(--accent) transition-[width] duration-300"
                style={{ width: `${percent}%` }}
              />
            </div>
            <p className="text-[11px] text-content-faint">{percent.toFixed(0)}%</p>
          </div>
        ) : (
          <div className="flex items-center justify-end gap-2">
            <button
              onClick={() => useStore.setState({ pendingUpdate: null })}
              className="rounded-lg border border-border bg-surface-2 px-4 py-2 text-sm font-medium text-content transition-colors hover:bg-surface-3"
            >
              稍后
            </button>
            <button
              onClick={() => void download()}
              className="inline-flex items-center gap-2 rounded-lg bg-linear-to-b from-(--accent) to-(--accent-deep) px-4 py-2 text-sm font-semibold text-black shadow-lg transition-all hover:from-(--accent-bright) hover:to-(--accent)"
            >
              <Download className="size-4" />
              立即更新
            </button>
          </div>
        )}
      </div>
    </Modal>
  );
}
