import { useState } from "react";
import { toast } from "sonner";
import {
  CircleStop,
  ClipboardCopy,
  FolderOpen,
  Play,
  Plus,
  Server as ServerIcon,
  Trash2,
} from "lucide-react";

import { api } from "../lib/api";

import { ConfirmDialog } from "../components/ConfirmDialog";
import { ContextMenu, useContextMenu, type MenuItem } from "../components/ContextMenu";
import { CreateServerModal } from "../components/CreateServerModal";
import { ServerStatusPill } from "../components/servers/ServerStatusPill";
import { cn } from "../lib/cn";
import { openFolder } from "../lib/reveal";
import { flavorLabel, isLive, serverAddress } from "../lib/servers";
import { relativeTime } from "../lib/time";
import type { Server } from "../lib/types";
import { Button, EmptyState, PageHeader } from "../components/ui";
import { useStore } from "../store";

export function ServersView() {
  const servers = useStore((s) => s.servers);
  const software = useStore((s) => s.serverSoftware);
  const serverRunning = useStore((s) => s.serverRunning);
  const openServer = useStore((s) => s.openServer);
  const startServer = useStore((s) => s.startServer);
  const stopServer = useStore((s) => s.stopServer);
  const deleteServer = useStore((s) => s.deleteServer);

  const [creating, setCreating] = useState(false);
  const [removing, setRemoving] = useState<Server | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { menu, open: openMenu, close: closeMenu } = useContextMenu();

  const run = async (action: Promise<unknown>) => {
    setError(null);
    try {
      await action;
    } catch (cause) {
      setError(String(cause));
    }
  };

  const serverMenu = (server: Server): MenuItem[] => {
    const info = serverRunning[server.id];
    return [
      isLive(info)
        ? {
            label: "Stop",
            icon: CircleStop,
            onSelect: () => void run(stopServer(server.id)),
          }
        : {
            label: "Start",
            icon: Play,
            onSelect: () => void run(startServer(server.id)),
          },
      {
        label: "打开文件夹",
        icon: FolderOpen,
        onSelect: () => openFolder(server.dir),
      },
      {
        label: "复制启动命令",
        icon: ClipboardCopy,
        onSelect: () => {
          api
            .getServerLaunchCommand(server.id)
            .then(async (line) => {
              await navigator.clipboard.writeText(line);
              toast.success("已复制启动命令", { description: line });
            })
            .catch((cause) =>
              toast.error("无法复制启动命令", { description: String(cause) }),
            );
        },
      },
      {
        label: "移除",
        icon: Trash2,
        danger: true,
        onSelect: () => setRemoving(server),
      },
    ];
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <PageHeader
        title="服务器"
        subtitle={
          servers.length > 0
            ? `${servers.length} ${servers.length === 1 ? "server" : "servers"}`
            : undefined
        }
        actions={
          <Button onClick={() => setCreating(true)}>
            <Plus className="size-4" />
            Add server
          </Button>
        }
      />

      {error && (
        <div className="mx-8 mt-4 rounded-xl border border-danger/30 bg-danger/10 px-4 py-2.5 text-sm text-danger">
          {error}
        </div>
      )}

      {servers.length === 0 ? (
        <EmptyState
          icon={<ServerIcon className="size-6" />}
          title="暂无服务器"
          description="从 Minecraft 版本创建，或导入你已在使用的文件夹。"
          action={
            <Button onClick={() => setCreating(true)}>
              <Plus className="size-4" />
              Add your first server
            </Button>
          }
        />
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto px-8 py-5">
          <div className="flex flex-col gap-2">
            {servers.map((server) => {
              const info = serverRunning[server.id];
              return (
                <div
                  key={server.id}
                  onClick={() => openServer(server.id)}
                  onContextMenu={(event) => openMenu(event, serverMenu(server), server.name)}
                  className={cn(
                    "group flex cursor-pointer items-center gap-4 rounded-xl border border-border-soft bg-surface-2/40 px-4 py-3 transition-colors hover:border-border hover:bg-surface-2",
                    !server.available && "opacity-70",
                  )}
                >
                  <span className="grid size-10 shrink-0 place-items-center rounded-xl border border-border-soft bg-surface-3 text-content-muted">
                    <ServerIcon className="size-4.5" />
                  </span>

                  <div className="min-w-0 flex-1">
                    <div className="wrap-break-word text-sm font-medium text-content">{server.name}</div>
                    <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-content-muted">
                      <span>{flavorLabel(software, server.flavor)}</span>
                      <span className="text-content-faint">·</span>
                      <span>{server.version_id}</span>
                      <span className="text-content-faint">·</span>
                      <span className="font-mono">{serverAddress(server)}</span>
                      {server.last_started_at && (
                        <>
                          <span className="text-content-faint">·</span>
                          <span>last run {relativeTime(server.last_started_at * 1000)}</span>
                        </>
                      )}
                    </div>
                  </div>

                  <ServerStatusPill server={server} info={info} />

                  <button
                    onClick={(event) => {
                      event.stopPropagation();
                      void run(isLive(info) ? stopServer(server.id) : startServer(server.id));
                    }}
                    disabled={!server.available || !server.installed_at}
                    title={server.installed_at ? undefined : "请先安装此服务器"}
                    className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 text-[11px] font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:cursor-not-allowed disabled:opacity-50"
                  >
                    {isLive(info) ? (
                      <>
                        <CircleStop className="size-3.5" />
                        Stop
                      </>
                    ) : (
                      <>
                        <Play className="size-3.5" />
                        Start
                      </>
                    )}
                  </button>
                </div>
              );
            })}
          </div>
        </div>
      )}

      <CreateServerModal
        open={creating}
        onClose={() => setCreating(false)}
        onCreated={(id) => openServer(id)}
      />

      <ConfirmDialog
        open={!!removing}
        title={`Remove ${removing?.name ?? "this server"}?`}
        description={
          removing?.managed
            ? "Basalt 将删除此服务器文件夹，包括其中的世界。此操作无法撤销。"
            : "Basalt 将移除此服务器记录。文件夹及其中的所有内容会保留在原处。"
        }
        confirmLabel="移除"
        requireText={removing?.managed ? removing.name : undefined}
        onCancel={() => setRemoving(null)}
        onConfirm={async () => {
          if (!removing) return;
          await run(deleteServer(removing.id, removing.managed));
          setRemoving(null);
        }}
      />

      <ContextMenu menu={menu} onClose={closeMenu} />
    </div>
  );
}
