import { getCurrentWindow } from "@tauri-apps/api/window";
import { ArrowLeft, Minus, Square, X } from "lucide-react";

import { cn } from "../lib/cn";
import { useStore } from "../store";
import { ActivityCenter } from "./ActivityCenter";
import { PlayerHead } from "./Avatar";
import { Breadcrumbs } from "./Breadcrumbs";
import { RunningPill } from "./RunningPill";

const win = getCurrentWindow();

function Control({
  onClick,
  label,
  danger,
  immersive,
  children,
}: {
  onClick: () => void;
  label: string;
  danger?: boolean;
  immersive?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      aria-label={label}
      onClick={onClick}
      className={cn(
        "grid h-8 w-11 place-items-center transition-colors",
        immersive
          ? "text-white/75 drop-shadow-[0_1px_2px_rgba(0,0,0,0.9)]"
          : "text-content-faint",
        danger
          ? "hover:bg-danger hover:text-white"
          : immersive
            ? "hover:bg-white/15 hover:text-white"
            : "hover:bg-surface-3 hover:text-content",
      )}
    >
      {children}
    </button>
  );
}

export function TitleBar({ immersive = false }: { immersive?: boolean }) {
  const canGoBack = useStore((s) => s.viewStack.length > 0);
  const goBack = useStore((s) => s.goBack);
  const setView = useStore((s) => s.setView);
  const activeAccount = useStore((s) => s.accounts.find((a) => a.active));

  return (
    <div
      data-tauri-drag-region
      className={cn(
        "absolute inset-x-0 top-0 z-50 flex h-9 items-center justify-between",
        !immersive && "border-b border-border-soft bg-void/80 backdrop-blur",
      )}
    >
      {immersive && (
        <div
          className="pointer-events-none absolute inset-x-0 top-0 h-14 bg-linear-to-b from-black/25 via-black/8 to-transparent"
        />
      )}

      <div
        data-tauri-drag-region
        className="relative flex min-w-0 flex-1 items-center"
      >
        <button
          onClick={() => setView("accounts")}
          aria-label="mccsjs"
          className="group relative size-9 shrink-0 overflow-hidden rounded-xl transition-transform hover:scale-105 active:scale-95"
        >
          {activeAccount ? (
            <PlayerHead
              uuid={activeAccount.id}
              name={activeAccount.name}
              accountType={activeAccount.account_type}
              size={40}
              className="size-full rounded-xl"
            />
          ) : (
            <img
              src="/icon.webp"
              alt="mccsjs"
              className="size-full object-contain"
              draggable={false}
            />
          )}
        </button>
        {canGoBack && (
          <button
            onClick={goBack}
            aria-label="返回"
            title="返回"
            className={cn(
              "ml-1.5 grid size-8 place-items-center rounded-lg transition-colors",
              immersive
                ? "text-white/90 drop-shadow-[0_1px_2px_rgba(0,0,0,0.9)] hover:bg-white/15 hover:text-white"
                : "text-content hover:bg-surface-3",
            )}
          >
            <ArrowLeft className="size-5" />
          </button>
        )}
        <Breadcrumbs immersive={immersive} />
      </div>

      <div
        data-tauri-drag-region
        className={cn(
          "pointer-events-none absolute inset-x-0 text-center font-pixel text-[11px] tracking-[0.35em]",
          immersive
            ? "text-white/70 drop-shadow-[0_1px_3px_rgba(0,0,0,0.95)]"
            : "text-content-faint",
        )}
      >
        mccsjs Launcher
      </div>

      <div data-tauri-drag-region className="relative flex shrink-0 items-center">
        <RunningPill immersive={immersive} />
        <ActivityCenter immersive={immersive} />
        <Control label="最小化" immersive={immersive} onClick={() => win.minimize()}>
          <Minus className="size-3.5" />
        </Control>
        <Control label="最大化" immersive={immersive} onClick={() => win.toggleMaximize()}>
          <Square className="size-3" />
        </Control>
        <Control label="关闭" danger immersive={immersive} onClick={() => win.close()}>
          <X className="size-3.5" />
        </Control>
      </div>
    </div>
  );
}
