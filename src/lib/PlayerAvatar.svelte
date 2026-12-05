<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';

  interface Props {
    accountId: string;
    name: string;
    size?: number;
    large?: boolean;
  }

  let { accountId, name, size = 24, large = false }: Props = $props();
  let image = $state<string | null>(null);

  const TINTS = ['#e4ecfa', '#fdf1e5', '#e7f4ea', '#f2eaf7'];
  const INKS = ['#184b8c', '#8a5b2c', '#2f7048', '#6b4a8c'];

  function tint(value: string) {
    let hash = 0;
    for (const char of value) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
    return { bg: TINTS[hash % TINTS.length], ink: INKS[hash % INKS.length] };
  }

  function cached(key: string) {
    try {
      return localStorage.getItem(`mcl-head:${key}`);
    } catch {
      return null;
    }
  }

  function store(key: string, value: string) {
    try {
      localStorage.setItem(`mcl-head:${key}`, value);
    } catch {
      // 存储不可用时直接显示
    }
  }

  function renderHead(source: string): Promise<string> {
    return new Promise((resolve, reject) => {
      const img = new Image();
      img.crossOrigin = 'anonymous';
      img.onload = () => {
        if (img.width < 64 || img.height < 32) {
          reject(new Error('皮肤尺寸无效'));
          return;
        }
        const canvas = document.createElement('canvas');
        const scale = img.width / 64;
        const faceX = 8 * scale;
        const faceY = 8 * scale;
        const hatX = 40 * scale;
        const hatY = 8 * scale;
        const hasHat = img.width >= 64 && img.height >= 64;
        const out = document.createElement('canvas');
        out.width = 64;
        out.height = 64;
        const ctx = out.getContext('2d');
        if (!ctx) {
          reject(new Error('无法创建画布'));
          return;
        }
        ctx.imageSmoothingEnabled = false;
        ctx.drawImage(img, faceX, faceY, 8 * scale, 8 * scale, 0, 0, 64, 64);
        if (hasHat) {
          const probe = document.createElement('canvas');
          probe.width = img.width;
          probe.height = img.height;
          const pctx = probe.getContext('2d');
          if (pctx) {
            pctx.drawImage(img, 0, 0);
            const data = pctx.getImageData(hatX, hatY, 8 * scale, 8 * scale).data;
            let transparent = false;
            for (let i = 3; i < data.length; i += 4) {
              if (data[i] < 128) {
                transparent = true;
                break;
              }
            }
            if (transparent) {
              ctx.drawImage(img, hatX, hatY, 8 * scale, 8 * scale, 0, 0, 64, 64);
            }
          }
        }
        resolve(out.toDataURL('image/png'));
      };
      img.onerror = () => reject(new Error('皮肤加载失败'));
      img.src = source;
    });
  }

  onMount(() => {
    let active = true;
    const cachedHead = cached(accountId);
    if (cachedHead) {
      image = cachedHead;
      return;
    }
    invoke<string | null>('get_skin_url', { id: accountId })
      .then((url) => {
        if (!url || !active) return;
        return renderHead(url)
          .then((head) => {
            if (!active) return;
            image = head;
            store(accountId, head);
          })
          .catch(() => {});
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  });

  let tone = $derived(tint(name));
  let dimension = $derived(large ? 38 : size);

</script>

<style>
  .account-avatar { display: grid; width: var(--size, 30px); height: var(--size, 30px); flex: 0 0 auto; place-items: center; object-fit: cover; color: var(--avatar-ink, #2c2e31); background: var(--avatar, #fdf1e5); border: 1px solid rgba(0, 0, 0, .06); border-radius: 6px; font-size: 12px; font-weight: 700; image-rendering: pixelated; }
  .account-avatar.large { width: 38px; height: 38px; font-size: 15px; }
</style>


{#if image}
  <img class:large class="account-avatar" src={image} alt={name} width={dimension} height={dimension} style={`--size:${dimension}px`} />
{:else}
  <span class:large class="account-avatar" style={`--size:${dimension}px;--avatar:${tone.bg};--avatar-ink:${tone.ink}`}>{name.slice(0, 1).toUpperCase()}</span>
{/if}
