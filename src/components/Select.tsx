import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, Search } from "lucide-react";

import { cn } from "../lib/cn";

const MENU_MAX_HEIGHT = 280;

export function Select({
  value,
  options,
  onChange,
  placeholder = "请选择",
  label,
  compact,
  searchable,
  searchPlaceholder = "搜索",
  emptyText = "没有匹配项",
  labels,
}: {
  value: string | null;
  options: string[];
  onChange: (value: string) => void;
  placeholder?: string;
  label?: string;
  compact?: boolean;
  searchable?: boolean;
  searchPlaceholder?: string;
  emptyText?: string;
  labels?: Record<string, string>;
}) {
  const [open, setOpen] = useState(false);
  const [rect, setRect] = useState<DOMRect | null>(null);
  const [query, setQuery] = useState("");
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const shown = useMemo(() => {
    if (!searchable) return options;
    const needle = query.trim().toLowerCase();
    if (!needle) return options;
    return options.filter((option) => option.toLowerCase().includes(needle));
  }, [options, searchable, query]);

  const toggle = () => {
    if (!open && triggerRef.current) {
      setRect(triggerRef.current.getBoundingClientRect());
    }
    if (!open) setQuery("");
    setOpen((v) => !v);
  };

  useEffect(() => {
    if (!open || !searchable) return;
    const frame = requestAnimationFrame(() => searchRef.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [open, searchable]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (!triggerRef.current?.contains(target) && !menuRef.current?.contains(target)) {
        setOpen(false);
      }
    };
    const close = () => setOpen(false);
    const onScroll = (e: Event) => {
      if (menuRef.current?.contains(e.target as Node)) return;
      setOpen(false);
    };
    window.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [open]);

  const openUp =
    rect !== null &&
    window.innerHeight - rect.bottom < MENU_MAX_HEIGHT + 8 &&
    rect.top > MENU_MAX_HEIGHT + 8;

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        onClick={toggle}
        className={cn(
          "flex w-full items-center justify-between gap-2 rounded-lg border border-border bg-void text-content outline-none transition-colors focus:border-(--accent)",
          compact ? "px-2.5 py-1.5 text-xs" : "px-3 py-2 text-sm",
        )}
      >
        <span className="flex min-w-0 items-center gap-1.5">
          {label && <span className="shrink-0 text-content-faint">{label}</span>}
          <span className={cn("truncate", !value && "text-content-faint")}>
            {value ? (labels?.[value] ?? value) : placeholder}
          </span>
        </span>
        <ChevronDown
          className={cn(
            "shrink-0 text-content-faint transition-transform",
            compact ? "size-3.5" : "size-4",
            open && "rotate-180",
          )}
        />
      </button>

      {open &&
        rect &&
        createPortal(
          <div
            ref={menuRef}
            style={{
              position: "fixed",
              left: rect.left,
              width: rect.width,
              maxHeight: MENU_MAX_HEIGHT,
              ...(openUp
                ? { bottom: window.innerHeight - rect.top + 4 }
                : { top: rect.bottom + 4 }),
            }}
            className="z-100 flex flex-col overflow-hidden rounded-lg border border-white/60 bg-white/95 shadow-2xl shadow-black/30"
          >
            {searchable && (
              <div className="flex shrink-0 items-center gap-2 border-b border-[#0b1626]/10 px-2.5 py-2">
                <Search className="size-3.5 shrink-0 text-[#3c5068]" />
                <input
                  ref={searchRef}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder={searchPlaceholder}
                  className="min-w-0 flex-1 bg-transparent text-xs text-[#0b1626] outline-none placeholder:text-[#3c5068]"
                />
              </div>
            )}
            <div className="min-h-0 flex-1 overflow-y-auto py-1">
              {shown.length === 0 ? (
                <div className="px-3 py-3 text-center text-xs text-[#3c5068]">
                  {emptyText}
                </div>
              ) : (
                shown.map((option) => (
                  <button
                    key={option}
                    type="button"
                    onPointerDown={(e) => e.stopPropagation()}
                    onClick={() => {
                      onChange(option);
                      setOpen(false);
                    }}
                    className={cn(
                      "flex w-full items-center justify-between text-left transition-colors",
                      compact ? "px-2.5 py-1.5 text-xs" : "px-3 py-2 text-sm",
                      option === value
                        ? "bg-[#0b1626]/10 font-medium text-[#0b1626]"
                        : "text-[#22354c] hover:bg-[#0b1626]/8 hover:text-[#0b1626]",
                    )}
                  >
                    <span className={cn("truncate", compact ? "text-xs" : "")}>
                      {labels?.[option] ?? option}
                    </span>
                    {option === value && (
                      <Check className="size-3.5 shrink-0 text-(--accent)" />
                    )}
                  </button>
                ))
              )}
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}
