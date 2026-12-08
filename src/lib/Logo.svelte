<script lang="ts">
  let { size = 26 }: { size?: number } = $props();
</script>

<!-- Three server units in a rack, each with a slot and a status light: the mark of Server Manager. -->
<svg width={size} height={size} viewBox="0 0 26 26" fill="currentColor" fill-rule="evenodd" aria-hidden="true">
  <path d="M4.5 3H21.5A1.5 1.5 0 0 1 23 4.5V7A1.5 1.5 0 0 1 21.5 8.5H4.5A1.5 1.5 0 0 1 3 7V4.5A1.5 1.5 0 0 1 4.5 3ZM6 5H13V6.5H6ZM18.35 5.75A1.15 1.15 0 1 0 20.65 5.75A1.15 1.15 0 1 0 18.35 5.75Z" />
  <path d="M4.5 10.25H21.5A1.5 1.5 0 0 1 23 11.75V14.25A1.5 1.5 0 0 1 21.5 15.75H4.5A1.5 1.5 0 0 1 3 14.25V11.75A1.5 1.5 0 0 1 4.5 10.25ZM6 12.25H13V13.75H6ZM18.35 13A1.15 1.15 0 1 0 20.65 13A1.15 1.15 0 1 0 18.35 13Z" />
  <path d="M4.5 17.5H21.5A1.5 1.5 0 0 1 23 19V21.5A1.5 1.5 0 0 1 21.5 23H4.5A1.5 1.5 0 0 1 3 21.5V19A1.5 1.5 0 0 1 4.5 17.5ZM6 19.5H13V21H6ZM18.35 20.25A1.15 1.15 0 1 0 20.65 20.25A1.15 1.15 0 1 0 18.35 20.25Z" />
</svg>
