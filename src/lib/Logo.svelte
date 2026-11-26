<script lang="ts">
  let { size = 26 }: { size?: number } = $props();
</script>

<!-- Servers falling into line: the mark of All Shall Align. -->
<svg width={size} height={size} viewBox="0 0 26 26" fill="currentColor" aria-hidden="true">
  <rect x="5" y="3" width="2" height="20" />
  <rect x="9" y="5" width="13" height="3" rx="1" />
  <rect x="9" y="11.5" width="9" height="3" rx="1" />
  <rect x="9" y="18" width="11" height="3" rx="1" />
</svg>
