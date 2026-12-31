import { useEffect, useState } from "react";
import { Globe, Loader2, TriangleAlert } from "lucide-react";

import { api } from "../lib/api";
import type { WorldSummary } from "../lib/types";
import { Modal, ModalHeader } from "./Modal";

export function WorldPickerModal({
  instanceId,
  onSelect,
  onClose,
}: {
  instanceId: string | null;
  onSelect: (world: string) => void;
  onClose: () => void;
}) {
  const [worlds, setWorlds] = useState<WorldSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!instanceId) return;
    let live = true;
    setWorlds(null);
    setError(null);
    api
      .listInstanceWorlds(instanceId)
      .then((found) => live && setWorlds(found))
      .catch((cause) => live && setError(String(cause)));
    return () => {
      live = false;
    };
  }, [instanceId]);

  return (
    <Modal
      open={!!instanceId}
      onClose={onClose}
      size="wide"
      className="h-[min(480px,calc(100vh-48px))]"
      labelledBy="drop-world-title"
    >
      <ModalHeader
        id="drop-world-title"
        title="选择世界"
        subtitle="数据包会安装到所选世界"
        icon={
          <div className="grid size-9 place-items-center rounded-xl border border-border-soft bg-surface-2 text-(--accent-ink)">
            <Globe className="size-4" />
          </div>
        }
        onClose={onClose}
      />
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
        {!worlds && !error && (
          <div className="grid place-items-center py-12 text-content-faint">
            <Loader2 className="size-5 animate-spin" />
          </div>
        )}
        {error && (
          <div className="flex gap-2.5 rounded-xl border border-danger/25 bg-danger/[0.07] px-3.5 py-3 text-xs text-(--danger-ink)">
            <TriangleAlert className="mt-0.5 size-4 shrink-0" />
            <span className="wrap-break-word">{error}</span>
          </div>
        )}
        {worlds && worlds.length === 0 && (
          <div className="py-12 text-center text-sm text-content-muted">
            这个实例还没有世界，先进游戏创建一个世界。
          </div>
        )}
        {worlds && worlds.length > 0 && (
          <div className="flex flex-col gap-1">
            {worlds.map((world) => (
              <button
                key={world.folder_name}
                onClick={() => onSelect(world.folder_name)}
                className="flex items-center gap-3 rounded-lg px-3 py-2.5 text-left transition-colors hover:bg-surface-2"
              >
                <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-surface-3 text-content-faint">
                  <Globe className="size-4" />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[13px] font-medium text-content">
                    {world.name}
                  </span>
                  <span className="block truncate text-[11px] text-content-faint">
                    {world.folder_name}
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
