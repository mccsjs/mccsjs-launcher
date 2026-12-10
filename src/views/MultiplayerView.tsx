import { useState, useEffect, useRef } from "react";
import { Users, DoorOpen, KeyRound, Loader2, Copy, LogOut, RefreshCw, Download } from "lucide-react";
import { toast } from "sonner";

import { api } from "../lib/api";
import type { TerracottaStatus, MultiplayerPhase } from "../lib/types";
import { cn } from "../lib/cn";

const PHASE_LABEL: Record<MultiplayerPhase, string> = {
  idle: "空闲",
  host_scanning: "扫描局域网世界…",
  host_starting: "正在启动房间…",
  host_ready: "房间已就绪",
  guest_connecting: "正在连接房主…",
  guest_entering: "正在进入房间…",
  guest_ready: "已进入房间",
  failed: "联机失败",
};

const POLL_MS = 1500;

export function MultiplayerView() {
  const [status, setStatus] = useState<TerracottaStatus | null>(null);
  const [player, setPlayer] = useState("");
  const [room, setRoom] = useState("");
  const [busy, setBusy] = useState(false);
  const [installing, setInstalling] = useState(false);
  const timer = useRef<ReturnType<typeof setInterval> | null>(null);

  const refresh = async () => {
    try {
      const next = await api.terracottaStatus();
      setStatus(next);
    } catch {
      // 状态查询失败静默轮询重试
    }
  };

  useEffect(() => {
    void refresh();
    timer.current = setInterval(() => void refresh(), POLL_MS);
    return () => {
      if (timer.current) clearInterval(timer.current);
    };
  }, []);

  const snapshot = status?.snapshot ?? null;
  const phase = (snapshot?.phase ?? "idle") as MultiplayerPhase;
  const roomCode = snapshot?.room ?? null;
  const running = status?.running ?? false;

  const ensureCore = async () => {
    if (status?.installed) return true;
    setInstalling(true);
    try {
      await api.installTerracotta();
      await refresh();
      toast.success("陶瓦联机核心已安装");
      return true;
    } catch (cause) {
      toast.error(`核心安装失败：${String(cause)}`);
      return false;
    } finally {
      setInstalling(false);
    }
  };

  const host = async () => {
    if (!(await ensureCore())) return;
    setBusy(true);
    try {
      const name = player.trim() || "房主";
      await api.hostTerracotta(name);
      toast.success("正在创建房间，请在游戏中「对局域网开放」世界");
      await refresh();
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      setBusy(false);
    }
  };

  const join = async () => {
    if (!room.trim()) {
      toast.error("请输入邀请码");
      return;
    }
    if (!(await ensureCore())) return;
    setBusy(true);
    try {
      const name = player.trim() || "玩家";
      await api.joinTerracotta(name, room.trim());
      toast.success("正在加入房间…");
      await refresh();
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      setBusy(false);
    }
  };

  const stop = async () => {
    try {
      await api.stopTerracotta();
      toast.success("已停止联机");
      await refresh();
    } catch (cause) {
      toast.error(String(cause));
    }
  };

  const copyCode = () => {
    if (!roomCode) return;
    void navigator.clipboard.writeText(roomCode);
    toast.success("邀请码已复制");
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center justify-between px-6 pt-5 pb-3">
        <h1 className="flex items-center gap-2 font-display text-xl font-semibold text-content">
          <Users className="size-5 text-(--accent)" />
          陶瓦联机
        </h1>
      </div>

      <div className="flex-1 overflow-y-auto px-6 pb-6">
        {!status?.installed && !installing && (
          <div className="mb-4 flex items-center justify-between gap-4 rounded-xl border border-warn/30 bg-warn/10 px-4 py-3">
            <span className="text-xs text-warn">
              首次使用需下载联机核心（约 8 MB），可点击下方按钮手动安装，或直接创建/加入房间自动安装。
            </span>
            <button
              onClick={async () => {
                setInstalling(true);
                try {
                  await api.installTerracotta();
                  await refresh();
                  toast.success("陶瓦联机核心已安装");
                } catch (cause) {
                  toast.error(`核心安装失败：${String(cause)}`);
                } finally {
                  setInstalling(false);
                }
              }}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-warn/40 bg-warn/15 px-3 py-1.5 text-xs font-semibold text-warn transition-colors hover:bg-warn/25"
            >
              {installing ? <Loader2 className="size-3.5 animate-spin" /> : <Download className="size-3.5" />}
              下载核心
            </button>
          </div>
        )}

        {/* 玩家名 */}
        <div className="mb-4 flex items-center gap-3">
          <span className="text-xs text-content-faint">玩家名</span>
          <input
            value={player}
            onChange={(e) => setPlayer(e.target.value)}
            placeholder="留空则使用默认名"
            className="w-56 rounded-lg border border-border bg-void px-3 py-1.5 text-sm text-content outline-none transition-colors focus:border-(--accent)"
          />
        </div>

        {/* 状态卡片 */}
        <div className="mb-4 rounded-2xl border border-border-soft bg-surface-2/60 p-5">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-xs text-content-faint">当前状态</div>
              <div
                className={cn(
                  "mt-1 font-display text-lg font-semibold",
                  phase === "failed" ? "text-danger" : phase === "idle" ? "text-content" : "text-ok",
                )}
              >
                {PHASE_LABEL[phase]}
              </div>
            </div>
            <div className="text-right">
              <div className="text-xs text-content-faint">核心</div>
              <div className="mt-1 text-sm text-content">
                {status?.installed ? "已安装" : installing ? "安装中…" : "未安装"}
              </div>
            </div>
          </div>
          {snapshot?.error && (
            <p className="mt-3 rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-xs text-danger">
              {snapshot.error}
            </p>
          )}
          {running && (
            <button
              onClick={() => void stop()}
              className="mt-3 inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface-3 px-3 py-1.5 text-xs font-medium text-content-muted transition-colors hover:text-content"
            >
              <LogOut className="size-3.5" />
              停止联机
            </button>
          )}
        </div>

        {/* 建房 / 进房 */}
        <div className="grid gap-4 md:grid-cols-2">
          <div className="rounded-2xl border border-border-soft bg-surface-2/60 p-5">
            <div className="mb-3 flex items-center gap-2">
              <DoorOpen className="size-4 text-ok" />
              <h2 className="font-display text-sm font-semibold text-content">创建房间（房主）</h2>
            </div>
            <p className="mb-3 text-xs leading-relaxed text-content-muted">
              先在游戏中「对局域网开放」一个世界，再点下方按钮。陶瓦会自动打通与你好友的链路。
            </p>
            <button
              onClick={() => void host()}
              disabled={busy}
              className="inline-flex items-center gap-2 rounded-lg bg-linear-to-b from-(--accent) to-(--accent-deep) px-4 py-2 text-sm font-semibold text-black shadow-lg transition-all hover:from-(--accent-bright) hover:to-(--accent) disabled:opacity-50"
            >
              {busy ? <Loader2 className="size-4 animate-spin" /> : <DoorOpen className="size-4" />}
              创建房间
            </button>
          </div>

          <div className="rounded-2xl border border-border-soft bg-surface-2/60 p-5">
            <div className="mb-3 flex items-center gap-2">
              <KeyRound className="size-4 text-(--accent)" />
              <h2 className="font-display text-sm font-semibold text-content">加入房间（访客）</h2>
            </div>
            <input
              value={room}
              onChange={(e) => setRoom(e.target.value)}
              placeholder="输入房主的邀请码"
              className="mb-3 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content outline-none transition-colors focus:border-(--accent)"
            />
            <button
              onClick={() => void join()}
              disabled={busy}
              className="inline-flex items-center gap-2 rounded-lg bg-linear-to-b from-(--accent) to-(--accent-deep) px-4 py-2 text-sm font-semibold text-black shadow-lg transition-all hover:from-(--accent-bright) hover:to-(--accent) disabled:opacity-50"
            >
              {busy ? <Loader2 className="size-4 animate-spin" /> : <KeyRound className="size-4" />}
              加入房间
            </button>
          </div>
        </div>

        {/* 邀请码展示 */}
        {roomCode && (
          <div className="mt-4 rounded-2xl border border-border-soft bg-surface-2/60 p-5">
            <div className="mb-2 text-xs text-content-faint">邀请码（分享给好友）</div>
            <div className="flex items-center justify-between gap-4">
              <span className="selectable break-all font-display text-3xl font-bold tracking-widest text-content">
                {roomCode}
              </span>
              <button
                onClick={copyCode}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-border bg-surface-3 px-3 py-1.5 text-xs font-medium text-content-muted transition-colors hover:text-content"
              >
                <Copy className="size-3.5" />
                复制
              </button>
            </div>
          </div>
        )}

        <div className="mt-4 flex items-center gap-2 text-[11px] text-content-faint">
          <RefreshCw className="size-3" />
          联机由陶瓦（Terracotta）提供技术支持 · 状态每 1.5 秒自动刷新
        </div>
      </div>
    </div>
  );
}
