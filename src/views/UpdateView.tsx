import { useState, useEffect } from "react";
import { Download, History, RefreshCw, FileText, Check, Loader2 } from "lucide-react";
import { toast } from "sonner";

import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import { useStore } from "../store";
import {
  loadAnnouncementHistory,
  ignoreUpdateVersion,
  clearIgnoredUpdateVersion,
  loadIgnoredUpdateVersion,
  type SavedAnnouncement,
} from "../components/UpdateModal";

export function UpdateView() {
  const appInfo = useStore((s) => s.appInfo);
  const pendingUpdate = useStore((s) => s.pendingUpdate);
  const updateProgress = useStore((s) => s.updateProgress);
  const updateDownloading = useStore((s) => s.updateDownloading);
  const [checking, setChecking] = useState(false);
  const [checkResult, setCheckResult] = useState<string | null>(null);
  const [history, setHistory] = useState<SavedAnnouncement[]>([]);

  useEffect(() => {
    setHistory(loadAnnouncementHistory());
  }, []);

  const check = async () => {
    setChecking(true);
    setCheckResult(null);
    try {
      const channel = appInfo?.build_channel ?? "release";
      const info = await api.checkAppUpdate(channel);
      if (info) {
        useStore.setState({ pendingUpdate: info });
        setCheckResult(`发现新版本 v${info.version}`);
        toast.success(`发现新版本 v${info.version}`);
      } else {
        setCheckResult("已是最新版本");
      }
    } catch {
      setCheckResult("检查更新失败，请稍后重试");
    } finally {
      setChecking(false);
    }
  };

  const download = async () => {
    if (!pendingUpdate) return;
    try {
      const path = await api.downloadAppUpdate(pendingUpdate);
      await api.installAppUpdate(path);
      window.location.reload();
    } catch {
      useStore.setState({ updateDownloading: false, updateProgress: null });
      toast.error("更新失败");
    }
  };

  const currentVersion = appInfo?.version ?? "?";
  const latestVersion = pendingUpdate?.version;
  const downloading = updateDownloading;
  const downloaded = updateProgress?.downloaded ?? 0;
  const total = updateProgress?.total ?? pendingUpdate?.size ?? 0;
  const percent = total > 0 ? Math.min(100, (downloaded / total) * 100) : 0;
  const ignored = loadIgnoredUpdateVersion();
  const isIgnored = ignored === latestVersion;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center justify-between px-6 pt-5 pb-3">
        <h1 className="font-display text-xl font-semibold text-content">启动器更新</h1>
        <button
          onClick={() => void check()}
          disabled={checking}
          className="inline-flex items-center gap-2 rounded-lg border border-border bg-surface-2 px-3 py-2 text-sm font-medium text-content transition-colors hover:bg-surface-3 disabled:opacity-50"
        >
          {checking ? (
            <Loader2 className="size-4 animate-spin" />
          ) : (
            <RefreshCw className="size-4" />
          )}
          检查更新
        </button>
      </div>

      {checkResult && (
        <div className="mx-6 mb-3 rounded-lg border border-border bg-surface-2/60 px-4 py-2.5 text-sm text-content-muted">
          {checkResult}
        </div>
      )}

      <div className="flex-1 overflow-y-auto px-6 pb-6">
        {/* 当前版本 */}
        <div className="mb-4 rounded-2xl border border-border-soft bg-surface-2/60 p-5">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-xs text-content-faint">当前版本</div>
              <div className="mt-1 font-display text-2xl font-bold text-content">v{currentVersion}</div>
            </div>
            {latestVersion && (
              <div className="text-right">
                <div className="text-xs text-content-faint">最新版本</div>
                <div className="mt-1 flex items-center justify-end gap-1.5">
                  <span className="font-display text-2xl font-bold text-ok">v{latestVersion}</span>
                  {isIgnored && (
                    <button
                      onClick={() => clearIgnoredUpdateVersion(latestVersion)}
                      className="rounded border border-border px-1.5 py-0.5 text-[10px] text-content-faint hover:text-content"
                    >
                      已忽略
                    </button>
                  )}
                </div>
              </div>
            )}
          </div>
        </div>

        {/* 更新公告 */}
        {pendingUpdate && pendingUpdate.notes && (
          <div className="mb-4 rounded-2xl border border-border-soft bg-surface-2/60 p-5">
            <div className="mb-3 flex items-center gap-2">
              <FileText className="size-4 text-(--accent)" />
              <h2 className="font-display text-sm font-semibold text-content">更新公告 v{latestVersion}</h2>
            </div>
            <div className="max-h-[40vh] overflow-y-auto whitespace-pre-wrap text-sm leading-relaxed text-content-muted">
              {pendingUpdate.notes}
            </div>
            {!downloading && (
              <div className="mt-4 flex items-center justify-end gap-2">
                  <button
                    onClick={() => {
                      ignoreUpdateVersion(latestVersion!);
                      useStore.setState({ pendingUpdate: null });
                      setCheckResult("已忽略此版本");
                    }}
                    className="rounded-lg border border-border bg-surface-3 px-4 py-2 text-sm font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content"
                  >
                    本次忽略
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
            {downloading && (
              <div className="mt-4 flex flex-col gap-2">
                <div className="flex items-center justify-between text-xs text-content-muted">
                  <span className="flex items-center gap-1.5">
                    <Loader2 className="size-3.5 animate-spin" />
                    正在下载…
                  </span>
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
            )}
          </div>
        )}

        {/* 版本历史 */}
        <div className="rounded-2xl border border-border-soft bg-surface-2/60 p-5">
          <div className="mb-3 flex items-center gap-2">
            <History className="size-4 text-content-faint" />
            <h2 className="font-display text-sm font-semibold text-content">版本历史</h2>
          </div>
          {history.length === 0 ? (
            <p className="text-sm text-content-faint">暂无更新公告。</p>
          ) : (
            <div className="flex flex-col gap-2">
              {history.map((entry) => (
                <details key={entry.version} className="group rounded-xl border border-border-soft bg-surface-3/60">
                  <summary className="flex cursor-pointer items-center justify-between gap-3 px-4 py-3 text-sm transition-colors hover:bg-surface-3">
                    <span className="flex items-center gap-2">
                      <span className="font-medium text-content">v{entry.version}</span>
                      {entry.version === currentVersion && (
                        <span className="flex items-center gap-1 rounded bg-ok/15 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                          <Check className="size-2.5" />
                          当前
                        </span>
                      )}
                    </span>
                    <span className="text-xs text-content-faint">
                      {entry.published_at ? new Date(entry.published_at).toLocaleDateString("zh-CN") : ""}
                    </span>
                  </summary>
                  <div className="border-t border-border-soft px-4 py-3 text-sm leading-relaxed text-content-muted">
                    {entry.notes ?? "暂无更新内容。"}
                  </div>
                </details>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
