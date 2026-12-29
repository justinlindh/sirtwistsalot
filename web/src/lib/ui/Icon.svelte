<script lang="ts">
  import type { PageId } from '../state/view.svelte.ts';

  let { name }: { name: PageId | 'more' } = $props();

  const paths: Record<PageId | 'more', string> = {
    more: 'M5 7h14M5 12h14M5 17h14',
    machine: 'M12 3 4 7.500v9L12 21l8-4.500v-9zM4 7.500l8 4.500 8-4.500M12 12v9',
    times: 'M12 5.500a8 8 0 1 1 0 16 8 8 0 0 1 0-16M12 9v4.500l2.500 2.500M9.500 2.500h5M12 2.500v3',
    practice: 'M4 4h16v16H4zM9.330 4v5.330H4M20 14.670h-5.330V20M15 7.500h2M7.500 15v2M12 12h.010',
    cameras: 'M3 7h4l2-3h6l2 3h4v13H3zM12 9.500a3.500 3.500 0 1 1 0 7 3.500 3.500 0 0 1 0-7',
    cube: 'M4 4h16v16H4zM9.330 4v16M14.670 4v16M4 9.330h16M4 14.670h16',
    tune: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 4.500v5M9 14.500v5',
    calibrate: 'M12 4a8 8 0 1 1 0 16 8 8 0 0 1 0-16M12 1v6M12 17v6M1 12h6M17 12h6',
    history: 'M4 12a8 8 0 1 0 2.500-5.800M4 3v4h4M12 7.500V12l3 2',
    famous: 'M7 4h10v5a5 5 0 0 1-10 0zM7 5.500H3.500V7A3.500 3.500 0 0 0 7 10.500M17 5.500h3.500V7a3.500 3.500 0 0 1-3.500 3.500M12 14v4M8 20.500h8M9.500 18h5',
    system: 'M6 6h12v12H6zM9.500 2.500V6M14.500 2.500V6M9.500 18v3.500M14.500 18v3.500M2.500 9.500H6M2.500 14.500H6M18 9.500h3.500M18 14.500h3.500',
  };
</script>

<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" aria-hidden="true">
  <path d={paths[name]} />
</svg>
