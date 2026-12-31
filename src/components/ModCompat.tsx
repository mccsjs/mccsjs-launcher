import { TriangleAlert } from "lucide-react";

import { Modal, ModalHeader } from "./Modal";

export interface IncompatibleMod {
  name: string;
  reason: string;
}

export function ModCompat({
  incompatible,
  onInstallAll,
  onSkip,
  onClose,
}: {
  incompatible: IncompatibleMod[] | null;
  onInstallAll: () => void;
  onSkip: () => void;
  onClose: () => void;
}) {
  return (
    <Modal
      open={!!incompatible}
      onClose={onClose}
      size="lg"
      labelledBy="mod-compat-title"
    >
      <ModalHeader
        id="mod-compat-title"
        title="模组兼容性警告"
        subtitle="部分模组与实例的加载器不匹配"
        icon={
          <div className="grid size-9 place-items-center rounded-xl border border-border-soft bg-surface-2 text-(--warn-ink)">
            <TriangleAlert className="size-4" />
          </div>
        }
        onClose={onClose}
      />
      <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto px-5 py-4">
        <p className="text-[11px] text-content-faint">
          以下模组可能无法在当前实例上运行，导入后游戏可能无法启动。
        </p>
        {(incompatible ?? []).map((mod) => (
          <div
            key={mod.name}
            className="flex gap-2.5 rounded-xl border border-warn/25 bg-warn/[0.07] px-3.5 py-2.5 text-xs text-(--warn-ink)"
          >
            <TriangleAlert className="mt-0.5 size-4 shrink-0" />
            <span className="min-w-0">
              <span className="block truncate font-medium">{mod.name}</span>
              <span className="block wrap-break-word">{mod.reason}</span>
            </span>
          </div>
        ))}
      </div>
      <div className="flex justify-end gap-2 px-5 pb-5">
        <button
          onClick={onClose}
          className="rounded-lg px-4 py-2 text-sm font-medium text-content-muted transition-colors hover:text-content"
        >
          取消
        </button>
        <button
          onClick={onSkip}
          className="rounded-lg border border-border-soft bg-surface-2 px-4 py-2 text-sm font-medium text-content transition-colors hover:bg-surface-3"
        >
          跳过不兼容
        </button>
        <button
          onClick={onInstallAll}
          className="inline-flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-all [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))]"
        >
          仍然安装
        </button>
      </div>
    </Modal>
  );
}
