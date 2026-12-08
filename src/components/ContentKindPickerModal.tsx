import { Database, Palette } from "lucide-react";

import type { DroppedPath } from "../lib/types";
import { Modal, ModalHeader } from "./Modal";

const OPTIONS: Record<
  string,
  { title: string; description: string; icon: typeof Palette }
> = {
  resourcepacks: {
    title: "材质包",
    description: "安装到实例的 resourcepacks 目录",
    icon: Palette,
  },
  datapacks: {
    title: "数据包",
    description: "安装到指定世界的 datapacks 目录",
    icon: Database,
  },
};

export function ContentKindPickerModal({
  item,
  onSelect,
  onClose,
}: {
  item: DroppedPath | null;
  onSelect: (kind: string) => void;
  onClose: () => void;
}) {
  const candidates = item?.content_candidates ?? [];

  return (
    <Modal
      open={!!item}
      onClose={onClose}
      size="lg"
      labelledBy="drop-kind-title"
    >
      <ModalHeader
        id="drop-kind-title"
        title="这是哪种内容？"
        subtitle={item?.name}
        icon={
          <div className="grid size-9 place-items-center rounded-xl border border-border-soft bg-surface-2 text-(--accent)">
            <Palette className="size-4" />
          </div>
        }
        onClose={onClose}
      />
      <div className="flex flex-col gap-2 px-5 py-4">
        <p className="text-[11px] text-content-faint">
          这个文件同时包含材质包和数据包的结构，请选择要安装的类型。
        </p>
        {candidates.map((kind) => {
          const option = OPTIONS[kind];
          if (!option) return null;
          const Icon = option.icon;
          return (
            <button
              key={kind}
              onClick={() => onSelect(kind)}
              className="flex items-center gap-3 rounded-xl border border-border-soft bg-surface-2/50 px-4 py-3 text-left transition-colors hover:border-(--accent)/40 hover:bg-surface-2"
            >
              <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-surface-3 text-(--accent)">
                <Icon className="size-5" />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block text-[13px] font-semibold text-content">
                  {option.title}
                </span>
                <span className="block text-[11px] text-content-faint">
                  {option.description}
                </span>
              </span>
            </button>
          );
        })}
      </div>
    </Modal>
  );
}
