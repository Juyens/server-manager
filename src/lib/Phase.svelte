<script lang="ts">
  import type { Phase } from "./api";

  let { phase }: { phase: Phase } = $props();

  const TEXT: Record<Phase, string> = {
    stopped: "Apagado",
    starting: "Arrancando",
    running: "Encendido",
    stopping: "Apagando",
    crashed: "Falló",
  };
</script>

<span class="dot {phase}" title={TEXT[phase]}><span class="hidden">{TEXT[phase]}</span></span>

<style>
  .dot { width: 9px; height: 9px; border-radius: 50%; flex: none; background: var(--line-strong); }
  .starting, .stopping { background: var(--warn); }
  .running { background: var(--ok); }
  .crashed { background: var(--bad); }
</style>
