<script lang="ts">
  import { iconMap, type IconName } from './icons';

  interface Props {
    name: IconName;
    size?: number;
    class?: string;
  }

  let { name, size = 18, class: className = '' }: Props = $props();
  let content = $derived(iconMap[name] ?? '');
</script>

<svg
  class={className}
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {@html content}
</svg>
