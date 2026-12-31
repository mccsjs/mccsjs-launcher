import { AnimatePresence, motion } from "motion/react";
import { RotateCcw, TriangleAlert, X } from "lucide-react";

import { useStore } from "../store";

export function RecoveryBanner() {
  const interrupted = useStore((s) => s.interrupted);
  const dismiss = useStore((s) => s.dismissInterrupted);
  const openDiscover = useStore((s) => s.openDiscover);

  const count = interrupted.length;
  if (count === 0) return null;

  const packs = interrupted.filter((op) => op.kind === "modpack_install");

  return (
    <AnimatePresence>
      <motion.div
        initial={{ opacity: 0, y: -8 }}
        animate={{ opacity: 1, y: 0 }}
        exit={{ opacity: 0, y: -8 }}
        className="mx-6 mt-3 flex items-start gap-3 rounded-xl border border-warn/30 bg-warn/10 px-4 py-3"
      >
        <TriangleAlert className="mt-0.5 size-4 shrink-0 text-(--warn-ink)" />
        <div className="min-w-0 flex-1">
          <div className="text-sm font-medium text-(--warn-ink)">
            启动器关闭时有 {count} 个下载未完成
          </div>
          <div className="mt-0.5 text-xs text-(--warn-ink)/80">
            部分文件已被删除。
            {packs.length > 0 &&
              ` ${packs.length === 1 ? "整合包实例已" : "这些整合包实例已"}删除：${packs
                .map((p) => p.title)
                .join(", ")}.`}
          </div>
        </div>

        {packs.length > 0 && (
          <button
            onClick={() => {
              dismiss();
              openDiscover("modpacks", null);
            }}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-warn/40 bg-warn/10 px-3 py-1.5 text-xs font-semibold text-(--warn-ink) transition-colors hover:bg-warn/20"
          >
            <RotateCcw className="size-3.5" />
            重新安装
          </button>
        )}

        <button
          onClick={dismiss}
          aria-label="忽略"
          className="grid size-7 shrink-0 place-items-center rounded-md text-(--warn-ink)/70 transition-colors hover:bg-warn/15 hover:text-(--warn-ink)"
        >
          <X className="size-3.5" />
        </button>
      </motion.div>
    </AnimatePresence>
  );
}
