import { useState } from "react";
import { LogIn, UserCircle2 } from "lucide-react";

import { cn } from "../lib/cn";
import { Trash2 } from "lucide-react";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { Button, EmptyState } from "../components/ui";
import { PlayerHead } from "../components/Avatar";
import { AppearancePanel } from "../components/AppearancePanel";
import { SignInModal, type LoginMode } from "../components/SignInModal";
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
          accountType={accountType}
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
                  ? "第三方账户"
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
          title={`移除 ${name}`}
          className="grid size-8 shrink-0 place-items-center rounded-lg text-content-faint transition-colors hover:bg-danger/15 hover:text-(--danger-ink)"
        >
          <Trash2 className="size-4" />
        </button>
      </div>
    </div>
  );
}

export function AccountsView() {
  const [loginMode, setLoginMode] = useState<LoginMode | null>(null);
  const [removing, setRemoving] = useState<AccountView | null>(null);
  const accounts = useStore((s) => s.accounts);
  const setActiveAccount = useStore((s) => s.setActiveAccount);
  const removeAccount = useStore((s) => s.removeAccount);

  const active = accounts.find((a) => a.active) ?? null;

  return (
    <div className="glass-modal m-3 flex min-h-0 flex-1 flex-col overflow-hidden rounded-[24px]">
      <div className="flex items-center justify-between gap-4 border-b border-border-soft px-8 py-3.5">
        <div className="flex items-baseline gap-3">
          <h1 className="font-display text-[1rem] font-semibold tracking-tight text-content">
            账户
          </h1>
          {accounts.length > 0 && (
            <span className="text-xs text-content-faint">已登录 {accounts.length} 个</span>
          )}
        </div>
        <Button onClick={() => setLoginMode("microsoft")}>
          <LogIn className="size-4" />
          创建账号
        </Button>
      </div>

      {accounts.length === 0 ? (
        <EmptyState
          icon={<UserCircle2 className="size-6" />}
          title="暂无账户"
          description="添加账户以在线启动 Minecraft。"
          action={
            <Button onClick={() => setLoginMode("microsoft")}>
              <LogIn className="size-4" />
              创建账号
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


      {removing && (
        <ConfirmDialog
          open
          title={`退出登录 ${removing.name}？`}
          description="账户将从启动器移除。"
          confirmLabel="退出登录"
          onConfirm={async () => {
            await removeAccount(removing.id);
            setRemoving(null);
          }}
          onCancel={() => setRemoving(null)}
        />
      )}

      <SignInModal mode={loginMode} onClose={() => setLoginMode(null)} />
    </div>
  );
}
