import { convertFileSrc } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";

import { accentFromImage, preblurredBackdrop, syncGlassBackgrounds } from "../lib/accent";
import { api } from "../lib/api";
import { mediaSrc } from "../lib/media";
import type { VersionMedia } from "../lib/types";
import { useStore } from "../store";

interface HeroImage {
  src: string;
  file?: string;
  pixelated: boolean;
}

const DEFAULT_BACKDROP = "/bg.webp";

function GridFallback({ src }: { src: string }) {
  return (
    <div className="hero-breathe absolute inset-0">
      <img
        src={src}
        alt=""
        draggable={false}
        className="absolute inset-0 h-full w-full object-cover"
      />
    </div>
  );
}

export function HeroArt({
  media,
  instanceId,
  onAccent,
}: {
  media: VersionMedia | null;
  instanceId: string;
  onAccent?: (hex: string | null) => void;
}) {
  const anyRunning = useStore((s) => Object.values(s.running).some((r) => r.state === "running"));
  const homeBackground = useStore((s) => s.settings?.home_background ?? null);
  const backdrop = homeBackground ? convertFileSrc(homeBackground) : DEFAULT_BACKDROP;
  const [images, setImages] = useState<HeroImage[]>([]);
  const [index, setIndex] = useState(0);

  useEffect(() => {
    const base: HeroImage[] = [
      { src: backdrop, file: homeBackground ?? undefined, pixelated: false },
    ];
    const cover: HeroImage[] = media
      ? [
          {
            src: mediaSrc(media),
            file: media.local ? media.image_url : undefined,
            pixelated: !media.local,
          },
        ]
      : [];
    // 顺序：实例封面 → 游玩截图 → 全局背景兜底
    setImages([...cover, ...base]);
    setIndex(0);
    if (!instanceId) return;
    let alive = true;
    void api
      .listScreenshots(instanceId)
      .then((shots) => {
        if (!alive) return;
        const extra = shots.slice(0, 4).map((shot) => ({
          src: convertFileSrc(shot.path),
          file: shot.path,
          pixelated: false,
        }));
        setImages([...cover, ...extra, ...base]);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [instanceId, media?.image_url, backdrop]);

  useEffect(() => {
    if (images.length < 2 || anyRunning) return;
    const timer = window.setInterval(() => {
      if (!document.hidden) setIndex((i) => (i + 1) % images.length);
    }, 30_000);
    return () => window.clearInterval(timer);
  }, [images.length, anyRunning]);

  const image = images[index];

  useEffect(() => {
    if (!image) return;
    let alive = true;
    const url = image.src.replace(/"/g, '\\"');
    const root = document.documentElement;
    root.style.setProperty("--hero-src", `url("${url}")`);
    const probe = new Image();
    probe.onload = () => {
      if (!alive) return;
      root.style.setProperty("--hero-natural-w", String(probe.naturalWidth));
      root.style.setProperty("--hero-natural-h", String(probe.naturalHeight));
      if (image.file) return;
      const blurred = preblurredBackdrop(probe);
      if (blurred) {
        root.style.setProperty("--hero-blur-src", `url("${blurred}")`);
        root.style.removeProperty("--glass-blur-fallback");
      } else {
        root.style.removeProperty("--hero-blur-src");
        root.style.setProperty("--glass-blur-fallback", "blur(12px) saturate(108%)");
      }
      syncGlassBackgrounds();
    };
    probe.src = image.src;

    if (image.file) {
      void api.getImagePalette(image.file).then((palette) => {
        if (!alive) return;
        if (palette.blur) {
          root.style.setProperty("--hero-blur-src", `url("${palette.blur}")`);
          root.style.removeProperty("--glass-blur-fallback");
        } else {
          root.style.removeProperty("--hero-blur-src");
          root.style.setProperty("--glass-blur-fallback", "blur(12px) saturate(108%)");
        }
        syncGlassBackgrounds();
        if (palette.accent) onAccent?.(palette.accent);
      });
    } else if (onAccent) {
      void accentFromImage(image.src).then((hex) => {
        if (alive) onAccent(hex);
      });
    }
    return () => {
      alive = false;
    };
  }, [image?.src, image?.file, onAccent]);

  if (!image) return <GridFallback src={backdrop} />;

  return (
    <div className="hero-breathe absolute inset-0">
      <AnimatePresence mode="popLayout">
        <motion.img
          key={image.src}
          src={image.src}
          initial={{ opacity: 0, scale: 1.03 }}
          animate={{ opacity: 1, scale: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.6, ease: "easeOut" }}
          className={`absolute inset-0 h-full w-full object-cover ${image.pixelated ? "[image-rendering:pixelated]" : ""}`}
          draggable={false}
        />
      </AnimatePresence>
    </div>
  );
}
