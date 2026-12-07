import { useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, Copy, ExternalLink, Link, Loader2, TriangleAlert } from "lucide-react";

import { Button } from "./ui";
import { Modal, ModalHeader } from "./Modal";
import { useStore } from "../store";

type Tab = "microsoft" | "offline" | "yggdrasil";

const TABS: Array<{ id: Tab; label: string }> = [
  { id: "microsoft", label: "微软账户" },
  { id: "offline", label: "离线登录" },
  { id: "yggdrasil", label: "皮肤站" },
];

export function SignInModal() {
  const auth = useStore((s) => s.auth);
  const resetAuth = useStore((s) => s.resetAuth);
  const addOfflineAccount = useStore((s) => s.addOfflineAccount);
  const yggdrasilLogin = useStore((s) => s.yggdrasilLogin);
  const yggdrasilSelectProfile = useStore((s) => s.yggdrasilSelectProfile);
  const [tab, setTab] = useState<Tab>("microsoft");
  const [copied, setCopied] = useState<"code" | "link" | null>(null);
  const [name, setName] = useState("");
  const [apiRoot, setApiRoot] = useState("https://littleskin.cn/api/yggdrasil");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");

  const open = auth.status !== "idle";
  const busy = auth.status === "starting";
  const currentTab = auth.mode ?? tab;

  const copy = async (what: "code" | "link") => {
    const text = what === "code" ? auth.userCode : auth.verificationUri;
    if (!text) return;
    await navigator.clipboard.writeText(text);
    setCopied(what);
    setTimeout(() => setCopied(null), 1500);
  };

  const selectTab = (next: Tab) => {
    if (open) return;
    setTab(next);
  };

  return (
    <Modal open={open} onClose={resetAuth} labelledBy="sign-in-title">
      <ModalHeader id="sign-in-title" title="添加账户" onClose={resetAuth} />

      {auth.status === "error" ? (
        <div className="px-5 py-6 text-center">
          <TriangleAlert className="mx-auto size-6 text-danger" />
          <div className="mt-2 font-display font-semibold text-content">登录失败</div>
          <p className="mt-1 wrap-break-word text-sm text-content-muted">{auth.message}</p>
          <Button variant="ghost" className="mt-5" onClick={resetAuth}>
            关闭
          </Button>
        </div>
      ) : (
        <>
          <div className="flex gap-1 border-b border-border-soft px-5 pt-2">
            {TABS.map((item) => (
              <button
                key={item.id}
                onClick={() => selectTab(item.id)}
                disabled={open}
                className={
                  currentTab === item.id
                    ? "border-b-2 border-(--accent) px-3 py-2 text-xs font-medium text-content"
                    : "px-3 py-2 text-xs text-content-faint hover:text-content"
                }
              >
                {item.label}
              </button>
            ))}
          </div>

          {currentTab === "microsoft" && (
            <div className="px-5 py-6">
              {auth.status === "idle" && (
                <div className="text-center">
                  <p className="text-sm text-content-muted">使用微软账户登录正版 Minecraft。</p>
                  <Button className="mt-4" onClick={() => useStore.getState().addAccount()}>
                    微软登录
                  </Button>
                </div>
              )}
              {busy && (
                <div className="flex items-center justify-center gap-2 py-12 text-sm text-content-muted">
                  <Loader2 className="size-4 animate-spin" />
                  正在启动登录
                </div>
              )}
              {auth.status === "pending" && (
                <div>
                  <p className="text-sm text-content-muted">打开登录页面并输入以下代码。</p>
                  <button
                    onClick={() => copy("code")}
                    className="group mt-4 flex w-full items-center justify-center gap-3 rounded-xl border border-border bg-void px-5 py-4"
                  >
                    <span className="font-mono text-2xl font-bold tracking-[0.25em] text-content">
                      {auth.userCode}
                    </span>
                    {copied === "code" ? (
                      <Check className="size-4 text-ok" />
                    ) : (
                      <Copy className="size-4 text-content-faint" />
                    )}
                  </button>
                  <div className="mt-4 flex gap-2">
                    <Button
                      className="flex-1"
                      onClick={() => auth.verificationUri && openUrl(auth.verificationUri)}
                    >
                      <ExternalLink className="size-4" />
                      打开登录页面
                    </Button>
                    <Button variant="ghost" onClick={() => copy("link")}>
                      {copied === "link" ? <Check className="size-4" /> : <Link className="size-4" />}
                      复制链接
                    </Button>
                  </div>
                  <div className="mt-4 flex items-center justify-center gap-2 text-xs text-content-faint">
                    <Loader2 className="size-3 animate-spin" />
                    等待你在浏览器中完成
                  </div>
                </div>
              )}
            </div>
          )}

          {currentTab === "offline" && (
            <div className="px-5 py-6">
              <p className="text-sm text-content-muted">输入玩家名即可离线进入游戏，无需联网。</p>
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="玩家名"
                className="mt-4 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content"
              />
              <Button
                className="mt-4 w-full"
                disabled={!name.trim() || busy}
                onClick={() => void addOfflineAccount(name.trim())}
              >
                {busy ? <Loader2 className="size-4 animate-spin" /> : null}
                离线登录
              </Button>
            </div>
          )}

          {currentTab === "yggdrasil" && (
            <div className="px-5 py-6">
              {auth.status === "pending" ? (
                <div>
                  <p className="text-sm text-content-muted">选择要使用的角色。</p>
                  <div className="mt-3 space-y-2">
                    {(() => {
                      try {
                        const pending = JSON.parse(auth.message ?? "{}");
                        return (pending.profiles ?? []).map(
                          (profile: { id: string; name: string }) => (
                            <button
                              key={profile.id}
                              onClick={() => void yggdrasilSelectProfile(profile.id)}
                              className="flex w-full items-center gap-3 rounded-lg border border-border bg-surface-2 px-3 py-2 text-left text-sm text-content hover:border-(--accent)"
                            >
                              {profile.name}
                            </button>
                          ),
                        );
                      } catch {
                        return null;
                      }
                    })()}
                  </div>
                </div>
              ) : (
                <div>
                  <p className="text-sm text-content-muted">
                    使用符合 authlib-injector 标准的皮肤站登录。
                  </p>
                  <input
                    value={apiRoot}
                    onChange={(e) => setApiRoot(e.target.value)}
                    placeholder="皮肤站 API 地址"
                    className="mt-4 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content"
                  />
                  <input
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    placeholder="账号"
                    className="mt-2 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content"
                  />
                  <input
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder="密码"
                    className="mt-2 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content"
                  />
                  <Button
                    className="mt-4 w-full"
                    disabled={!apiRoot.trim() || !username.trim() || !password || busy}
                    onClick={() => void yggdrasilLogin(apiRoot.trim(), username.trim(), password)}
                  >
                    {busy ? <Loader2 className="size-4 animate-spin" /> : null}
                    皮肤站登录
                  </Button>
                </div>
              )}
            </div>
          )}
        </>
      )}
    </Modal>
  );
}
