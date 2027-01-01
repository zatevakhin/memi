<script lang="ts" module>
  // Line icons on a 20x20 grid in the colour of the text.
  const paths = {
    close: ['M5 5l10 10', 'M15 5L5 15'],
    chevron: ['M8 5l5 5-5 5'],
    down: ['M5 8l5 5 5-5'],
    back: ['M12 5l-5 5 5 5'],
    check: ['M4.5 10.5l3.5 3.5 7.5-8'],
    search: ['M8.5 3.5a5 5 0 1 0 0 10a5 5 0 1 0 0-10z', 'M12.2 12.2L16.5 16.5'],
    warning: ['M10 3.5l7 12.5H3z', 'M10 8.5v3.5', 'M10 14v.2'],
    error: ['M10 3a7 7 0 1 0 0 14a7 7 0 1 0 0-14z', 'M7.8 7.8l4.4 4.4', 'M12.2 7.8l-4.4 4.4'],
    offline: ['M3 8a10 10 0 0 1 14 0', 'M5.8 11a6 6 0 0 1 8.4 0', 'M10 14.6v.2', 'M4 16L16 4'],
    hidden: ['M8.3 4.7A8 8 0 0 1 10 4.5c5 0 8 5.5 8 5.5a14 14 0 0 1-2 2.7', 'M13.3 14.7a8 8 0 0 1-3.3.8c-5 0-8-5.5-8-5.5a14 14 0 0 1 3.3-3.9', 'M11.8 11.8a2.5 2.5 0 0 1-3.6-3.6', 'M3.5 3.5l13 13'],
    copy: ['M7 7h9v9H7z', 'M4 13V4h9'],
    plus: ['M10 4v12', 'M4 10h12'],
    minus: ['M4 10h12'],
    fit: ['M4 8V4h4', 'M12 4h4v4', 'M16 12v4h-4', 'M8 16H4v-4'],
    graph: ['M5 3.5a2 2 0 1 0 0 4a2 2 0 1 0 0-4z', 'M15 5.5a2 2 0 1 0 0 4a2 2 0 1 0 0-4z', 'M8 13a2 2 0 1 0 0 4a2 2 0 1 0 0-4z', 'M7 5.9l6 1.2', 'M5.6 7.4l1.8 5.7', 'M13.8 9.1l-4.4 4.4'],
    pin: ['M7 3.5h6', 'M8 3.5v5L5.5 11h9L12 8.5v-5', 'M10 11v5.5'],
    auto: ['M10 3a7 7 0 1 0 0 14z', 'M10 3a7 7 0 0 1 0 14'],
    light: ['M10 6.5a3.5 3.5 0 1 0 0 7a3.5 3.5 0 1 0 0-7z', 'M10 2v1.5', 'M10 16.5V18', 'M2 10h1.5', 'M16.5 10H18', 'M4.3 4.3l1 1', 'M14.7 14.7l1 1', 'M4.3 15.7l1-1', 'M14.7 5.3l1-1'],
    dark: ['M16 11.8A6.5 6.5 0 1 1 8.2 4a5.2 5.2 0 0 0 7.8 7.8z'],
  };
  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name, size = 16 }: { name: IconName; size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
  {#each paths[name] as d (d)}<path {d} />{/each}
</svg>

<style>svg { display: block; flex: none; }</style>
