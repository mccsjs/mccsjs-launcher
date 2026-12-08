import { useEffect, useRef } from "react";

import { cn } from "../lib/cn";

export interface CropRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

const REFERENCE_WIDTH = 64;

export const FACE: CropRect = { x: 8, y: 8, w: 8, h: 8 };
export const FACE_OVERLAY: CropRect = { x: 40, y: 8, w: 8, h: 8 };
export const CAPE_FRONT: CropRect = { x: 1, y: 1, w: 10, h: 16 };

export function TextureCrop({
  url,
  crop,
  overlay,
  className,
  style,
}: {
  url: string;
  crop: CropRect;
  overlay?: CropRect;
  className?: string;
  style?: React.CSSProperties;
}) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let cancelled = false;

    const image = new Image();
    image.onload = () => {
      if (cancelled) return;
      const scale = image.naturalWidth / REFERENCE_WIDTH || 1;
      canvas.width = crop.w;
      canvas.height = crop.h;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      ctx.imageSmoothingEnabled = false;
      ctx.clearRect(0, 0, crop.w, crop.h);
      const draw = (rect: CropRect) =>
        ctx.drawImage(
          image,
          rect.x * scale,
          rect.y * scale,
          rect.w * scale,
          rect.h * scale,
          0,
          0,
          crop.w,
          crop.h,
        );
      draw(crop);
      if (overlay && image.naturalHeight >= image.naturalWidth) {
        draw(overlay);
      }
    };
    image.src = url;

    return () => {
      cancelled = true;
    };
  }, [url, crop, overlay]);

  return (
    <canvas
      ref={canvasRef}
      className={cn("[image-rendering:pixelated]", className)}
      style={style}
      aria-hidden
    />
  );
}
