import { Boxes } from "lucide-react";

import { LOADERS } from "../lib/loader";
import type { DroppedPath } from "../lib/types";
import { useStore } from "../store";
import { Modal, ModalHeader } from "./Modal";

export function InstancePicker({
  items,
  onSelect,
  onClose,
}: {
  items: DroppedPath[] | null;
  onSelect: (instanceId: string) => void;
  onClose: () => void;
}) {
  const instances = useStore((s) => s.instances);
  const selectedId = useStore((s) => s.selectedInstanceId);
  const ordered = selectedId
    ? [
        ...instances.filter((instance) => instance.id === selectedId),
        ...instances.filter((instance) => instance.id !== selectedId),
      ]
    : instances;

  return (
    <Modal
      open={!!items}
      onClose={onClose}
      size="wide"
      className="h-[min(520px,calc(100vh-48px))]"
      labelledBy="drop-instance-title"
    >
      <ModalHeader
        id="drop-instance-title"
        title="选择实例"
        subtitle={items ? `把 ${items.length} 项内容装到哪个实例` : undefined}
        icon={
          <div className="grid size-9 place-items-center rounded-xl border border-border-soft bg-surface-2 text-(--accent-ink)">
            <Boxes className="size-4" />
          </div>
        }
        onClose={onClose}
      />
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
        {instances.length === 0 ? (
          <div className="py-12 text-center text-sm text-content-muted">
            还没有实例，请先创建一个实例。
          </div>
        ) : (
          <div className="flex flex-col gap-1">
            {ordered.map((instance) => (
              <button
                key={instance.id}
                onClick={() => onSelect(instance.id)}
                className="flex items-center gap-3 rounded-lg px-3 py-2.5 text-left transition-colors hover:bg-surface-2"
              >
                <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-surface-3 text-content-faint">
                  <Boxes className="size-4" />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-1.5">
                    <span className="truncate text-[13px] font-medium text-content">
                      {instance.name}
                    </span>
                    {instance.id === selectedId && (
                      <span className="shrink-0 rounded-md bg-(--accent)/15 px-1.5 py-0.5 text-[10px] font-medium text-(--accent-ink)">
                        当前
                      </span>
                    )}
                  </span>
                  <span className="block truncate text-[11px] text-content-faint">
                    {instance.version_id || "版本未知"}
                    {instance.loader
                      ? ` · ${LOADERS.find((entry) => entry.id === instance.loader)?.label ?? instance.loader}`
                      : ""}
                  </span>
                </span>
              </button>
            ))}
          </div>
        )}
      </div>
    </Modal>
  );
}
