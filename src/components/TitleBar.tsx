import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Square, X } from "lucide-react";

import { cn } from "../lib/cn";
import { ActivityCenter } from "./ActivityCenter";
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

      <div data-tauri-drag-region className="relative min-w-0 flex-1" />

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
