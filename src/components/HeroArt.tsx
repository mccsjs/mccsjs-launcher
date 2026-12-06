import { convertFileSrc } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";

import { api } from "../lib/api";
import { mediaSrc } from "../lib/media";
import type { VersionMedia } from "../lib/types";
import { useStore } from "../store";

interface HeroImage {
  src: string;
  pixelated: boolean;
}

function GridFallback() {
  return (
    <div className="absolute inset-0">
      <div
        className="absolute inset-0"
        style={{
          backgroundImage: `
            linear-gradient(to right, rgba(255,255,255,0.035) 1px, transparent 1px),
            linear-gradient(to bottom, rgba(255,255,255,0.035) 1px, transparent 1px),
            linear-gradient(to right, rgba(255,255,255,0.05) 1px, transparent 1px),
            linear-gradient(to bottom, rgba(255,255,255,0.05) 1px, transparent 1px)`,
          backgroundSize: "32px 32px, 32px 32px, 128px 128px, 128px 128px",
        }}
      />
      <div className="pointer-events-none absolute -left-24 -top-24 size-72 rounded-full bg-(--accent-glow) blur-3xl transition-colors duration-500" />
    </div>
  );
}

export function HeroArt({
  media,
  instanceId,
}: {
  media: VersionMedia | null;
  instanceId: string;
}) {
  const anyRunning = useStore((s) => Object.values(s.running).some((r) => r.state === "running"));
  const [images, setImages] = useState<HeroImage[]>([]);
  const [index, setIndex] = useState(0);

  useEffect(() => {
    const cover: HeroImage[] = media
      ? [{ src: mediaSrc(media), pixelated: !media.local }]
      : [];
    setImages(cover);
    setIndex(0);
    let alive = true;
    void api
      .listScreenshots(instanceId)
      .then((shots) => {
        if (!alive) return;
        const extra = shots.slice(0, 4).map((shot) => ({
          src: convertFileSrc(shot.thumbnail ?? shot.path),
          pixelated: false,
        }));
        setImages([...cover, ...extra]);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [instanceId, media?.image_url]);

  useEffect(() => {
    if (images.length < 2 || anyRunning) return;
    const timer = window.setInterval(() => {
      if (!document.hidden) setIndex((i) => (i + 1) % images.length);
    }, 30_000);
    return () => window.clearInterval(timer);
  }, [images.length, anyRunning]);

  const image = images[index];
  if (!image) return <GridFallback />;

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
