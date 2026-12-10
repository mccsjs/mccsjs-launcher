import { useEffect, useRef, useState } from "react";
import { Download, FileText, Loader2 } from "lucide-react";
import { toast } from "sonner";

import { api } from "../lib/api";
import { localizeError } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import type { Task } from "../lib/types";
import { useStore } from "../store";
import { Modal, ModalHeader } from "./Modal";

const IGNORED_KEY = "mccsjs-ignored-update-version";

export function loadIgnoredUpdateVersion(): string | null {
  try {
    return localStorage.getItem(IGNORED_KEY);
  } catch {
    return null;
  }
}

export function ignoreUpdateVersion(version: string) {
  try {
    localStorage.setItem(IGNORED_KEY, version);
  } catch {
    // storage unavailable
  }
}

export function clearIgnoredUpdateVersion(version: string) {
  try {
    if (localStorage.getItem(IGNORED_KEY) === version) {
      localStorage.removeItem(IGNORED_KEY);
    }
  } catch {
    // storage unavailable
  }
}

const HISTORY_KEY = "mccsjs-update-announcements";

export interface SavedAnnouncement {
  version: string;
  notes: string | null;
  published_at: string | null;
}

export function loadAnnouncementHistory(): SavedAnnouncement[] {
  try {
    const raw = localStorage.getItem(HISTORY_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function saveAnnouncement(entry: SavedAnnouncement) {
  try {
    const list = loadAnnouncementHistory().filter((item) => item.version !== entry.version);
    list.unshift(entry);
    localStorage.setItem(HISTORY_KEY, JSON.stringify(list.slice(0, 30)));
  } catch {
    // storage unavailable
  }
}

export function UpdateModal() {
  const pendingUpdate = useStore((s) => s.pendingUpdate);
  const updateProgress = useStore((s) => s.updateProgress);
  const updateDownloading = useStore((s) => s.updateDownloading);
  const [showAnnouncement, setShowAnnouncement] = useState(false);
  const [installing, setInstalling] = useState(false);
  const taskRef = useRef<string | null>(null);

  useEffect(() => {
    const taskId = taskRef.current;
    if (!taskId || !updateProgress) return;
    useStore.setState((state) => {
      const task = state.tasks[taskId];
      if (!task) return {};
      return {
        tasks: {
          ...state.tasks,
          [taskId]: {
            ...task,
            downloaded_bytes: updateProgress.downloaded,
            total_bytes: updateProgress.total,
          },
        },
      };
    });
  }, [updateProgress]);

  if (!pendingUpdate) return null;

  const downloading = updateDownloading;
  const downloaded = updateProgress?.downloaded ?? 0;
  const total = updateProgress?.total ?? pendingUpdate.size ?? 0;
  const percent = total > 0 ? Math.min(100, (downloaded / total) * 100) : 0;
  const busy = downloading || installing;

  const patchTask = (patch: Partial<Task>) => {
    const taskId = taskRef.current;
    if (!taskId) return;
    useStore.setState((state) => {
      const task = state.tasks[taskId];
      if (!task) return {};
      return { tasks: { ...state.tasks, [taskId]: { ...task, ...patch } } };
    });
  };

  const download = async () => {
    if (!pendingUpdate) return;
    const current = useStore.getState().appInfo?.version ?? "?";
    const taskId = useStore.getState().beginOptimisticTask(
      "app_update",
      `更新启动器 v${pendingUpdate.version}`,
      { subtitle: `v${current} → v${pendingUpdate.version}` },
    );
    taskRef.current = taskId;
    patchTask({ stage: "downloading" });
    useStore.setState({ updateDownloading: true, updateProgress: null });
    try {
      const path = await api.downloadAppUpdate(pendingUpdate);
      setInstalling(true);
      patchTask({ stage: "installing" });
      await api.installAppUpdate(path);
      patchTask({
        state: "succeeded",
        stage: "done",
        completed: 1,
        total: 1,
        finished_at: Math.floor(Date.now() / 1000),
      });
      await api.restartApp();
    } catch (cause) {
      setInstalling(false);
      useStore.setState({ updateDownloading: false, updateProgress: null });
      patchTask({
        state: "failed",
        error: String(cause),
        finished_at: Math.floor(Date.now() / 1000),
      });
      taskRef.current = null;
      toast.error("更新失败", { description: localizeError(String(cause)) });
    }
  };

  return (
    <>
      <Modal
        open
        onClose={busy ? undefined : () => useStore.setState({ pendingUpdate: null })}
        size="md"
        labelledBy="update-title"
      >
        <ModalHeader
          id="update-title"
          title="发现新版本"
          subtitle={`v${pendingUpdate.version} 可用（当前 v${useStore.getState().appInfo?.version ?? "?"}）`}
          onClose={busy ? undefined : () => useStore.setState({ pendingUpdate: null })}
        />
        <div className="flex flex-col gap-4 px-5 py-5">
          {pendingUpdate.notes && (
            <div
              className="cursor-pointer rounded-lg border border-border bg-surface-2/60 px-3 py-2.5 text-xs text-content-muted transition-colors hover:bg-surface-2"
              onClick={() => setShowAnnouncement(true)}
            >
              <div className="flex items-center gap-1.5 font-medium text-content">
                <FileText className="size-3.5" />
                查看更新公告
              </div>
              <p className="mt-1.5 line-clamp-2 whitespace-pre-wrap">
                {pendingUpdate.notes}
              </p>
            </div>
          )}
          {installing ? (
            <div className="flex items-center gap-2 text-xs text-content-muted">
              <Loader2 className="size-3.5 animate-spin text-(--accent)" />
              正在安装，完成后会自动重启启动器…
            </div>
          ) : downloading ? (
            <div className="flex flex-col gap-3">
              <div className="flex items-center justify-between text-xs text-content-muted">
                <span className="flex items-center gap-1.5">
                  <Download className="size-3.5 animate-pulse" />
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
          ) : (
            <div className="flex items-center justify-end gap-2">
              <button
                onClick={() => {
                  ignoreUpdateVersion(pendingUpdate.version);
                  useStore.setState({ pendingUpdate: null });
                }}
                className="rounded-lg border border-border bg-surface-2 px-4 py-2 text-sm font-medium text-content transition-colors hover:bg-surface-3"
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
        </div>
      </Modal>

      {showAnnouncement && (
        <Modal
          open
          onClose={() => setShowAnnouncement(false)}
          size="lg"
          labelledBy="announcement-title"
        >
          <ModalHeader
            id="announcement-title"
            title="更新公告"
            subtitle={`v${pendingUpdate.version}`}
            onClose={() => setShowAnnouncement(false)}
          />
          <div className="max-h-[50vh] overflow-y-auto px-5 pb-5">
            <p className="whitespace-pre-wrap text-sm leading-relaxed text-content">
              {pendingUpdate.notes ?? "暂无更新内容。"}
            </p>
          </div>
        </Modal>
      )}
    </>
  );
}
