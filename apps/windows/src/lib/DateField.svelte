<script lang="ts">
  // Native `<input type="date">` renders MM/DD/YYYY in Windows/WebView2 even
  // when the app is Vietnamese. We keep the native picker (locale calendar,
  // keyboard support) but draw a dd/mm/yyyy value on top of it.
  let {
    id = undefined,
    value = $bindable(''),
    onchange = undefined
  }: { id?: string; value?: string; onchange?: (event: Event) => void } = $props();

  const display = $derived(
    value && value.length >= 10
      ? `${value.slice(8, 10)}/${value.slice(5, 7)}/${value.slice(0, 4)}`
      : ''
  );
</script>

<div class="date-field">
  <span class="date-display" aria-hidden="true">{display || 'dd/mm/yyyy'}</span>
  <input {id} class="date-native" type="date" bind:value {onchange} aria-label="Ngày" />
  <svg
    class="date-icon"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.7"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <rect x="3.5" y="5" width="17" height="15.5" rx="3" />
    <path d="M3.5 9.5h17M8 3.5v3M16 3.5v3" />
  </svg>
</div>
