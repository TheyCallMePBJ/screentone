<script lang="ts">
  let { label = 'Loading…' }: { label?: string } = $props();
</script>

<div class="spinner" role="status">
  <span class="dot"></span><span class="dot"></span><span class="dot"></span>
  <span class="label">{label}</span>
</div>

<style>
  .spinner {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 16px 0;
    color: var(--muted);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: currentColor;
    animation: pulse 1s infinite ease-in-out;
  }
  .dot:nth-child(2) {
    animation-delay: 0.15s;
  }
  .dot:nth-child(3) {
    animation-delay: 0.3s;
  }
  .label {
    margin-left: 6px;
  }
  @keyframes pulse {
    0%,
    100% {
      opacity: 0.25;
      transform: scale(0.8);
    }
    50% {
      opacity: 1;
      transform: scale(1);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dot {
      animation: none;
      opacity: 0.6;
    }
  }
</style>
