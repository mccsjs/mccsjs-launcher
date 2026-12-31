import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, Copy, ExternalLink, Link, Loader2, TriangleAlert } from "lucide-react";

import { Button } from "./ui";
import { Modal, ModalHeader } from "./Modal";
import { useStore } from "../store";

export type LoginMode = "microsoft" | "offline" | "yggdrasil";

const TABS: Array<{ id: LoginMode; label: string }> = [
  { id: "microsoft", label: "微软账户" },
  { id: "offline", label: "离线登录" },
  { id: "yggdrasil", label: "第三方" },
];

const LITTLESKIN = "https://littleskin.cn/api/yggdrasil";
const NAME_RE = /^[\p{L}\p{N}_]{1,16}$/u;
const UUID_RE = /^[a-fA-F0-9]{32}$/u;

export function SignInModal({
  mode,
  onClose,
}: {
  mode: LoginMode | null;
  onClose: () => void;
}) {
  const auth = useStore((s) => s.auth);
  const resetAuth = useStore((s) => s.resetAuth);
  const addAccount = useStore((s) => s.addAccount);
  const addOfflineAccount = useStore((s) => s.addOfflineAccount);
  const yggdrasilLogin = useStore((s) => s.yggdrasilLogin);
  const yggdrasilSelectProfile = useStore((s) => s.yggdrasilSelectProfile);
  const accounts = useStore((s) => s.accounts);

  const [tab, setTab] = useState<LoginMode>("microsoft");
  const [copied, setCopied] = useState<"code" | "link" | null>(null);
  const [name, setName] = useState("");
  const [customUuid, setCustomUuid] = useState(false);
  const [uuid, setUuid] = useState("");
  const [apiRoot, setApiRoot] = useState(LITTLESKIN);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");

  useEffect(() => {
    if (mode) {
      setTab(mode);
      resetAuth();
    }
  }, [mode, resetAuth]);

  const busy = auth.status === "starting" || auth.status === "pending";
  const activeTab = auth.mode ?? tab;
  const nameValid = NAME_RE.test(name.trim());
  const hasChinese = /\p{Script=Han}/u.test(name.trim());
  const uuidValid = !customUuid || uuidValidCheck(uuid);
  const uuidDuplicate =
    customUuid &&
    uuidValidCheck(uuid) &&
    accounts.some((a) => compactUuid(a.id) === compactUuid(uuid));
  const yggValid = !!apiRoot.trim() && !!username.trim() && !!password;

  const close = () => {
    resetAuth();
    onClose();
  };

  const switchTab = (next: LoginMode) => {
    resetAuth();
    setTab(next);
    setCopied(null);
  };

  const copy = async (what: "code" | "link") => {
    const text = what === "code" ? auth.userCode : auth.verificationUri;
    if (!text) return;
    await navigator.clipboard.writeText(text);
    setCopied(what);
    setTimeout(() => setCopied(null), 1500);
  };

  return (
    <Modal open={mode !== null} onClose={close} labelledBy="sign-in-title">
      <ModalHeader id="sign-in-title" title="创建账号" onClose={close} />

      <div className="flex gap-1 border-b border-border-soft px-5 pt-2">
        {TABS.map((item) => (
          <button
            key={item.id}
            onClick={() => switchTab(item.id)}
            className={
              activeTab === item.id
                ? "border-b-2 border-(--accent) px-3 py-2 text-xs font-medium text-content"
                : "px-3 py-2 text-xs text-content-faint hover:text-content"
            }
          >
            {item.label}
          </button>
        ))}
      </div>

      {auth.status === "error" ? (
        <div className="px-5 py-6 text-center">
          <TriangleAlert className="mx-auto size-6 text-(--danger-ink)" />
          <div className="mt-2 font-display font-semibold text-content">登录失败</div>
          <p className="mt-1 wrap-break-word text-sm text-content-muted">{auth.message}</p>
          <Button variant="ghost" className="mt-5" onClick={close}>
            关闭
          </Button>
        </div>
      ) : activeTab === "microsoft" ? (
        <div className="px-5 py-6">
          {auth.status === "idle" && (
            <div className="text-center">
              <p className="text-sm text-content-muted">
                使用微软账户登录正版 Minecraft。设备码环节需要能访问微软登录页面。
              </p>
              <Button className="mt-4" onClick={() => void addAccount()}>
                微软登录
              </Button>
            </div>
          )}
          {auth.status === "starting" && (
            <div className="flex items-center justify-center gap-2 py-12 text-sm text-content-muted">
              <Loader2 className="size-4 animate-spin" />
              正在请求设备码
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
                  <Check className="size-4 text-(--ok-ink)" />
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
      ) : activeTab === "offline" ? (
        <div className="px-5 py-6">
          <p className="text-sm text-content-muted">输入玩家名即可离线进入游戏，无需联网。</p>
          <label className="mt-4 block text-xs font-medium text-content-muted">玩家名</label>
          <input
            value={name}
            maxLength={16}
            onChange={(e) => setName(e.target.value)}
            placeholder="玩家名"
            className="mt-1 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content"
          />
          {name && !nameValid && (
            <p className="mt-1 text-xs text-(--danger-ink)">玩家名只能用字母、数字和下划线，最多 16 位</p>
          )}
          {hasChinese && (
            <p className="mt-1 text-xs text-content-muted">离线账户不建议使用中文名，部分服务器可能无法识别</p>
          )}
          <label className="mt-4 flex items-center gap-2 text-xs text-content-muted">
            <input
              type="checkbox"
              checked={customUuid}
              onChange={(e) => setCustomUuid(e.target.checked)}
            />
            自定义 UUID
          </label>
          {customUuid && (
            <>
              <input
                value={uuid}
                maxLength={36}
                onChange={(e) => setUuid(e.target.value)}
                placeholder="32 位十六进制 UUID"
                className="mt-2 w-full rounded-lg border border-border bg-void px-3 py-2 font-mono text-sm text-content"
              />
              {uuid && !uuidValid && <p className="mt-1 text-xs text-(--danger-ink)">UUID 格式不正确</p>}
              {uuidDuplicate && (
                <p className="mt-1 text-xs text-(--danger-ink)">该 UUID 已被其他账户使用</p>
              )}
            </>
          )}
          <Button
            className="mt-5 w-full"
            disabled={!nameValid || !uuidValid || uuidDuplicate || busy}
            onClick={() =>
              void addOfflineAccount(
                name.trim(),
                customUuid ? compactUuid(uuid) : undefined,
              ).then(() => {
                if (useStore.getState().auth.status === "idle") close();
              })
            }
          >
            {busy ? <Loader2 className="size-4 animate-spin" /> : null}
            离线登录
          </Button>
        </div>
      ) : (
        <div className="px-5 py-6">
          {auth.status === "pending" && auth.mode === "yggdrasil" ? (
            <div>
              <p className="text-sm text-content-muted">选择要使用的角色。</p>
              <div className="mt-3 max-h-60 space-y-2 overflow-y-auto">
                {profileList(auth.message).map((profile) => (
                  <button
                    key={profile.id}
                    onClick={() =>
                      void yggdrasilSelectProfile(profile.id).then(() => {
                        if (useStore.getState().auth.status === "idle") close();
                      })
                    }
                    className="flex w-full items-center gap-3 rounded-lg border border-border bg-surface-2 px-3 py-2 text-left text-sm text-content hover:border-(--accent)"
                  >
                    {profile.name}
                  </button>
                ))}
              </div>
            </div>
          ) : (
            <div>
              <Button variant="ghost" className="w-full" onClick={() => setApiRoot(LITTLESKIN)}>
                使用 LittleSkin 预设
              </Button>
              <label className="mt-4 block text-xs font-medium text-content-muted">API 地址</label>
              <input
                value={apiRoot}
                onChange={(e) => setApiRoot(e.target.value)}
                placeholder="第三方 API 地址"
                className="mt-1 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content"
              />
              <label className="mt-3 block text-xs font-medium text-content-muted">账号</label>
              <input
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                placeholder="账号"
                className="mt-1 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content"
              />
              <label className="mt-3 block text-xs font-medium text-content-muted">密码</label>
              <input
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="密码"
                className="mt-1 w-full rounded-lg border border-border bg-void px-3 py-2 text-sm text-content"
              />
              <Button
                className="mt-5 w-full"
                disabled={!yggValid || busy}
                onClick={() => void yggdrasilLogin(apiRoot.trim(), username.trim(), password)}
              >
                {busy ? <Loader2 className="size-4 animate-spin" /> : null}
                第三方登录
              </Button>
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}

function compactUuid(value: string): string {
  return value.split("-").join("").toLowerCase();
}

function uuidValidCheck(value: string): boolean {
  return UUID_RE.test(compactUuid(value));
}

function profileList(pending: string | undefined): Array<{ id: string; name: string }> {
  try {
    const parsed = JSON.parse(pending ?? "{}");
    return Array.isArray(parsed.profiles) ? parsed.profiles : [];
  } catch {
    return [];
  }
}
