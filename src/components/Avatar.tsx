import { useEffect, useState } from "react";

import { api } from "../lib/api";
import { cn } from "../lib/cn";
import { useStore } from "../store";

function skinHeadUrl(texture: string): string {
  const escaped = texture
    .replace(/&/g, "&amp;")
    .replace(/"/g, "&quot;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 8 8" shape-rendering="crispEdges"><image href="${escaped}" x="-8" y="-8" width="64" height="64" style="image-rendering:pixelated"/><image href="${escaped}" x="-40" y="-8" width="64" height="64" style="image-rendering:pixelated"/></svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

export function PlayerHead({
  uuid,
  name,
  accountType,
  size = 28,
  className,
}: {
  uuid: string;
  name: string;
  accountType?: string;
  size?: number;
  className?: string;
}) {
  const revision = useStore((s) => s.skinRevision);
  const localSkin = useStore((s) => s.skinHeads[uuid]);
  const [remoteSkin, setRemoteSkin] = useState<string | null>(null);
  const sources = [
    `https://mc-heads.net/avatar/${uuid}/${size * 2}?v=${revision}`,
    `https://minotar.net/helm/${uuid}/${size * 2}.png?v=${revision}`,
  ];
  const [sourceIndex, setSourceIndex] = useState(0);

  useEffect(() => {
    if (accountType !== "yggdrasil") {
      setRemoteSkin(null);
      return;
    }
    let live = true;
    setRemoteSkin(null);
    api
      .getAccountSkinUrl(uuid)
      .then((url) => live && setRemoteSkin(url))
      .catch(() => live && setRemoteSkin(null));
    return () => {
      live = false;
    };
  }, [uuid, accountType, revision]);

  const skin = localSkin ?? remoteSkin;
  if (skin) {
    return (
      <img
        src={skinHeadUrl(skin)}
        alt={name}
        className={cn("rounded-md [image-rendering:pixelated]", className)}
        style={{ width: size, height: size }}
        draggable={false}
      />
    );
  }

  if (sourceIndex >= sources.length) {
    return (
      <span
        className={cn(
          "grid place-items-center rounded-md bg-surface-3 font-bold text-content",
          className,
        )}
        style={{ width: size, height: size, fontSize: size * 0.4 }}
      >
        {name.slice(0, 1).toUpperCase()}
      </span>
    );
  }

  return (
    <img
      key={revision}
      src={sources[sourceIndex]}
      onError={() => setSourceIndex((i) => i + 1)}
      alt={name}
      className={cn("rounded-md [image-rendering:pixelated]", className)}
      style={{ width: size, height: size }}
      draggable={false}
    />
  );
}
