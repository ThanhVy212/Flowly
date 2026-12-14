<script lang="ts">
  import '../app.css';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { app } from '$lib/state.svelte';

  let { children } = $props();

  const links = [
    { href: '/', label: 'Tổng quan' },
    { href: '/add', label: 'Nhập tay' },
    { href: '/pending', label: 'Chờ duyệt' },
    { href: '/import', label: 'Nhập sao kê' }
  ];

  onMount(() => {
    app.refreshStatus();
  });
</script>

<div class="shell">
  <aside class="sidebar">
    <div class="brand">
      <span class="brand-mark">X</span>
      <span>Xu</span>
    </div>
    {#each links as link (link.href)}
      <a
        class="nav-link"
        class:active={page.url.pathname === link.href}
        href={link.href}
        data-sveltekit-preload-data="off">{link.label}</a
      >
    {/each}
    <div class="sidebar-foot">
      {#if app.status}
        <div><strong>DB</strong><br />{app.status.dbPath}</div>
        <div style="margin-top:8px">Thiết bị {app.status.deviceId.slice(0, 8)}…</div>
      {:else}
        Đang mở cơ sở dữ liệu…
      {/if}
    </div>
  </aside>

  <main class="main">
    <div class="topbar">
      <h1>{links.find((link) => link.href === page.url.pathname)?.label ?? 'Xu'}</h1>
      <div class="chips">
        {#if app.preview}
          <span class="chip">Xem trước (không có Tauri)</span>
        {/if}
        {#if app.status}
          {#if app.status.cipher}
            <span class="chip ok">SQLCipher <strong>{app.status.cipher}</strong></span>
          {:else}
            <span class="chip">DB không mã hóa</span>
          {/if}
          <span class="chip">Chờ duyệt <strong>{app.status.pendingCount}</strong></span>
          {#if app.status.backupStale}
            <span class="chip">Backup <strong>chưa có / đã cũ</strong></span>
          {:else}
            <span class="chip ok">Backup trong 7 ngày</span>
          {/if}
        {:else if app.loading}
          <span class="chip">Đang tải…</span>
        {/if}
      </div>
    </div>

    {#if app.preview}
      <div class="banner">
        Đây là chế độ xem trước giao diện trong trình duyệt với dữ liệu mẫu. Các
        thao tác ghi cần app Tauri (SQLCipher + WebView2).
      </div>
    {/if}

    {#if app.error}
      <div class="banner error">{app.error}</div>
    {/if}

    {@render children()}
  </main>
</div>
