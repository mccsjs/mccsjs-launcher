import { FileArchive, TriangleAlert } from "lucide-react";

import { formatBytes } from "../lib/format";
import type { DropNested } from "../lib/types";
import { Modal, ModalHeader } from "./Modal";

export function ArchiveConfirm({
  nested,
  onConfirm,
  onClose,
}: {
  nested: DropNested | null;
  onConfirm: () => void;
  onClose: () => void;
}) {
  return (
    <Modal
      open={!!nested}
      onClose={onClose}
      size="lg"
      labelledBy="nested-archive-title"
    >
      <ModalHeader
        id="nested-archive-title"
        title="解压嵌套压缩包"
        subtitle="压缩包内包含另一个压缩包"
        icon={
          <div className="grid size-9 place-items-center rounded-xl border border-border-soft bg-surface-2 text-(--accent-ink)">
            <FileArchive className="size-4" />
          </div>
        }
        onClose={onClose}
      />
      <div className="flex flex-col gap-4 px-5 py-4">
        <div className="flex gap-2.5 rounded-xl border border-warn/25 bg-warn/[0.07] px-3.5 py-3 text-xs text-(--warn-ink)">
          <TriangleAlert className="mt-0.5 size-4 shrink-0" />
          <span>
            解压后将识别嵌套压缩包的内容（约 {formatBytes(nested?.size ?? 0)}）。
            解压过程需要一些时间。
          </span>
        </div>
        <div className="text-[11px] text-content-faint">
          文件：{nested?.entry ?? ""}
        </div>
      </div>
      <div className="flex justify-end gap-2 px-5 pb-5">
        <button
          onClick={onClose}
          className="rounded-lg px-4 py-2 text-sm font-medium text-content-muted transition-colors hover:text-content"
        >
          取消
        </button>
        <button
          onClick={onConfirm}
          className="inline-flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-all [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))]"
        >
          解压并导入
        </button>
      </div>
    </Modal>
  );
}
