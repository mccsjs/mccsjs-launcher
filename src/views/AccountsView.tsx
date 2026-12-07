import { useState } from "react";
import { LogIn, Trash2, UserCircle2 } from "lucide-react";

import { cn } from "../lib/cn";
import { Button, EmptyState } from "../components/ui";
import { PlayerHead } from "../components/Avatar";
import { AppearancePanel } from "../components/AppearancePanel";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { SignInModal } from "../components/SignInModal";
import type { AccountView } from "../lib/types";
import { useStore } from "../store";

function AccountCard({
  id,
  name,
  accountType,
  active,
  onActivate,
  onRemove,
}: {
  id: string;
  name: string;
  accountType: string;
  active: boolean;
  onActivate: () => void;
  onRemove: () => void;
}) {
  return (
    <div
      className={cn(
        "flex flex-col gap-4 rounded-2xl border p-4 transition-colors",
        active
          ? "border-(--accent)/45 bg-(--accent-glow)/25"
          : "border-border-soft bg-surface-2/60 hover:border-border",
      )}
    >
      <div className="flex items-start gap-3">
        <PlayerHead
          uuid={id}
          name={name}
          size={52}
          className={cn(
            "shrink-0 rounded-xl",
            active && "shadow-lg shadow-(color:--accent-glow)",
          )}
        />
        <div className="min-w-0 flex-1">
          <div className="truncate font-display text-[1rem] font-semibold text-content">
            {name}
          </div>
          {active ? (
            <span className="mt-1.5 inline-block rounded-md border border-(--accent)/40 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-(--accent-bright)">
              活动中
            </span>
          ) : (
            <div className="mt-1 text-xs text-content-faint">
              {accountType === "offline"
                ? "离线账户"
                : accountType === "yggdrasil"
                  ? "皮肤站账户"
                  : "微软账户"}
            </div>
          )}
        </div>
      </div>

      <div className="mt-auto flex items-center gap-2">
        {active ? (
          <span className="flex-1 text-xs text-content-faint">用于每次启动</span>
        ) : (
          <button
            onClick={onActivate}
            className="flex-1 rounded-lg border border-border bg-surface-2 px-3 py-2 text-xs font-medium text-content transition-colors hover:bg-surface-3"
          >
            设为当前
          </button>
        )}
        <button
          onClick={onRemove}
          title={`Remove ${name}`}
          className="grid size-8 shrink-0 place-items-center rounded-lg text-content-faint transition-colors hover:bg-danger/15 hover:text-danger"
        >
          <Trash2 className="size-4" />
        </button>
      </div>
    </div>
  );
}

export function AccountsView() {
  const [removing, setRemoving] = useState<AccountView | null>(null);
  const accounts = useStore((s) => s.accounts);
  const auth = useStore((s) => s.auth);
  const addAccount = useStore((s) => s.addAccount);
  const setActiveAccount = useStore((s) => s.setActiveAccount);
  const removeAccount = useStore((s) => s.removeAccount);

  const busy = auth.status === "starting" || auth.status === "pending";
  const active = accounts.find((a) => a.active) ?? null;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center justify-between gap-4 border-b border-border-soft px-8 py-3.5">
        <div className="flex items-baseline gap-3">
          <h1 className="font-display text-[1rem] font-semibold tracking-tight text-content">
            账户
          </h1>
          {accounts.length > 0 && (
            <span className="text-xs text-content-faint">{accounts.length} signed in</span>
          )}
        </div>
        <Button onClick={addAccount} disabled={busy}>
          <LogIn className="size-4" />
          添加账户
        </Button>
      </div>

      {accounts.length === 0 ? (
        <EmptyState
          icon={<UserCircle2 className="size-6" />}
          title="暂无账户"
          description="添加账户以在线启动 Minecraft。"
          action={
            <Button onClick={addAccount}>
              <LogIn className="size-4" />
              添加账户
            </Button>
          }
        />
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
          <div className="grid gap-3 grid-cols-[repeat(auto-fill,minmax(17rem,1fr))]">
            {accounts.map((acc) => (
              <AccountCard
                key={acc.id}
                id={acc.id}
                name={acc.name}
                accountType={acc.account_type}
                active={acc.active}
                onActivate={() => setActiveAccount(acc.id)}
                onRemove={() => setRemoving(acc)}
              />
            ))}
          </div>

          {active && (
            <div className="mt-6">
              <AppearancePanel key={active.id} accountName={active.name} />
            </div>
          )}
        </div>
      )}

      <ConfirmDialog
        open={!!removing}
        title={removing ? `Sign out ${removing.name}?` : ""}
        description="账户将从 mccsjs 移除。Mojang 侧不受影响，你可随时重新登录。"
        confirmLabel="退出登录"
        onConfirm={async () => {
          if (removing) await removeAccount(removing.id);
          setRemoving(null);
        }}
        onCancel={() => setRemoving(null)}
      />

      <SignInModal />
    </div>
  );
}
