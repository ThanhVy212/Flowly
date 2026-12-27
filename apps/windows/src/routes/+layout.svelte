<script lang="ts">
  import '../app.css';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { isTauri } from '$lib/backend';
  import { formatMoney } from '$lib/format';
  import { app } from '$lib/state.svelte';

  let { children } = $props();

  // macOS-style sidebar: SF Symbols-ish line icons drawn inline (no icon font).
  const links = [
    {
      href: '/',
      label: 'Tổng quan',
      icon: '<rect x="3.5" y="3.5" width="7" height="7" rx="1.8"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.8"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.8"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.8"/>'
    },
    {
      href: '/add',
      label: 'Nhập tay',
      icon: '<rect x="3.5" y="3.5" width="17" height="17" rx="4.2"/><path d="M12 8.5v7M8.5 12h7"/>'
    },
    {
      href: '/transactions',
      label: 'Giao dịch',
      icon: '<path d="M9 6h11M9 12h11M9 18h11"/><circle cx="4.5" cy="6" r="1.1"/><circle cx="4.5" cy="12" r="1.1"/><circle cx="4.5" cy="18" r="1.1"/>'
    },
    {
      href: '/pending',
      label: 'Duyệt & phân loại',
      icon: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.6V12l3 1.8"/>'
    },
    {
      href: '/transfer',
      label: 'Chuyển khoản',
      icon: '<path d="M4 8h14M14.5 4.5 18 8l-3.5 3.5"/><path d="M20 16H6M9.5 12.5 6 16l3.5 3.5"/>'
    },
    {
      href: '/budgets',
      label: 'Ngân sách',
      icon: '<rect x="3.5" y="6" width="17" height="13" rx="3"/><path d="M3.5 10.5h17"/><path d="M16.5 15.2h.01"/>'
    },
    {
      href: '/recurring',
      label: 'Định kỳ',
      icon: '<path d="M17 2.8 20.5 6.3 17 9.8"/><path d="M3.8 11V9.2a3 3 0 0 1 3-3h13.5"/><path d="M7 21.2 3.5 17.7 7 14.2"/><path d="M20.2 13v1.8a3 3 0 0 1-3 3H3.7"/>'
    },
    {
      href: '/report',
      label: 'Báo cáo',
      icon: '<path d="M4 20h16"/><rect x="6" y="11" width="3" height="6" rx="1"/><rect x="10.5" y="7" width="3" height="10" rx="1"/><rect x="15" y="4" width="3" height="13" rx="1"/>'
    },
    {
      href: '/import',
      label: 'Nhập sao kê',
      icon: '<path d="M7 3.5h7l4 4v13H7z"/><path d="M14 3.5v4h4"/><path d="M12 11v6"/><path d="M9.5 14.5 12 17l2.5-2.5"/>'
    },
    {
      href: '/manage',
      label: 'Quản lý',
      icon: '<path d="M4 7h9M18 7h2M4 17h2M11 17h9"/><circle cx="15.5" cy="7" r="2.3"/><circle cx="8.5" cy="17" r="2.3"/>'
    },
    {
      href: '/settings',
      label: 'Cài đặt',
      icon: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3h.1a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9v.1a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>'
    }
  ];

  type ThemePref = 'auto' | 'light' | 'dark';

  const appearanceOptions: { id: ThemePref; label: string }[] = [
    { id: 'auto', label: 'Tự động' },
    { id: 'light', label: 'Sáng' },
    { id: 'dark', label: 'Tối' }
  ];

  const storedTheme = (): ThemePref => {
    if (typeof localStorage === 'undefined') return 'auto';
    const value = localStorage.getItem('xu-theme');
    return value === 'light' || value === 'dark' || value === 'auto' ? value : 'auto';
  };

  let themePref = $state<ThemePref>(storedTheme());
  let maximized = $state(false);

  const appWindow = isTauri ? getCurrentWindow() : null;

  function syncMaximized() {
    appWindow
      ?.isMaximized()
      .then((value) => {
        maximized = value;
      })
      .catch(() => {});
  }

  function minimizeWindow() {
    appWindow?.minimize().catch(() => {});
  }

  function toggleMaximize() {
    appWindow?.toggleMaximize().then(syncMaximized).catch(() => {});
  }

  function closeWindow() {
    appWindow?.close().catch(() => {});
  }

  function applyTheme(pref: ThemePref) {
    const dark =
      pref === 'dark' ||
      (pref === 'auto' && matchMedia('(prefers-color-scheme: dark)').matches);
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    try {
      localStorage.setItem('xu-theme', pref);
    } catch {
      // ignore storage failures (private mode)
    }
    themePref = pref;
    // Keep the native title bar in the same appearance as the content.
    if (isTauri) {
      getCurrentWindow()
        .setTheme(dark ? 'dark' : 'light')
        .catch(() => {});
    }
  }

  let flashedWeekKey = '';
  $effect(() => {
    const reminder = app.reminder;
    if (!isTauri || !reminder?.pending) return;
    if (flashedWeekKey === reminder.weekKey) return;
    flashedWeekKey = reminder.weekKey;
    // Flash the taskbar button once per weekly report as the offline desktop
    // alert; the banner below stays visible until the user acknowledges it.
    import('@tauri-apps/api/window')
      .then(({ UserAttentionType }) =>
        getCurrentWindow().requestUserAttention(UserAttentionType.Critical)
      )
      .catch(() => {});
  });

  onMount(() => {
    app.refreshStatus();
    app.refreshReminder();
    applyTheme(themePref);

    // Re-check periodically and when the window becomes visible so a report
    // due at Saturday midnight appears even if the app stays open all week.
    const reminderTimer = setInterval(() => app.refreshReminder(), 60_000);
    const onVisible = () => {
      if (document.visibilityState === 'visible') app.refreshReminder();
    };
    document.addEventListener('visibilitychange', onVisible);

    const media = matchMedia('(prefers-color-scheme: dark)');
    const onChange = () => {
      if (themePref === 'auto') applyTheme('auto');
    };
    media.addEventListener('change', onChange);
    window.addEventListener('resize', syncMaximized);
    syncMaximized();
    let unlistenResized: (() => void) | undefined;
    appWindow
      ?.onResized(syncMaximized)
      .then((unlisten) => {
        unlistenResized = unlisten;
      })
      .catch(() => {});
    return () => {
      clearInterval(reminderTimer);
      document.removeEventListener('visibilitychange', onVisible);
      media.removeEventListener('change', onChange);
      window.removeEventListener('resize', syncMaximized);
      unlistenResized?.();
    };
  });
</script>

<div class="shell">
  <header
    class="titlebar"
    role="toolbar"
    aria-label="Thanh tiêu đề cửa sổ"
    tabindex="-1"
    data-tauri-drag-region
    ondblclick={toggleMaximize}
  >
    <span class="titlebar-title">Flowly — Quản lý chi tiêu</span>
    <div
      class="window-controls"
      role="group"
      aria-label="Điều khiển cửa sổ"
      ondblclick={(event) => event.stopPropagation()}
    >
      <button
        type="button"
        class="win-btn min"
        aria-label="Thu nhỏ"
        title="Thu nhỏ"
        onclick={minimizeWindow}
      >
        <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M1 5h8" /></svg>
      </button>
      <button
        type="button"
        class="win-btn max"
        aria-label={maximized ? 'Khôi phục' : 'Phóng to'}
        title={maximized ? 'Khôi phục' : 'Phóng to'}
        onclick={toggleMaximize}
      >
        {#if maximized}
          <svg viewBox="0 0 10 10" aria-hidden="true">
            <path d="M3.2 1.2h5.6v5.6" />
            <rect x="1.2" y="3.2" width="5.6" height="5.6" />
          </svg>
        {:else}
          <svg viewBox="0 0 10 10" aria-hidden="true"><rect x="1.2" y="1.2" width="7.6" height="7.6" /></svg>
        {/if}
      </button>
      <button
        type="button"
        class="win-btn close"
        aria-label="Đóng"
        title="Đóng"
        onclick={closeWindow}
      >
        <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M1.2 1.2l7.6 7.6M8.8 1.2L1.2 8.8" /></svg>
      </button>
    </div>
  </header>

  <aside class="sidebar">
    <div class="brand">
      <img class="brand-mark" src="/flowly.svg" alt="" width="30" height="30" />
      <span>Flowly</span>
    </div>
    {#each links as link (link.href)}
      <a
        class="nav-link"
        class:active={page.url.pathname === link.href}
        href={link.href}
        data-sveltekit-preload-data="off"
      >
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.7"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          {@html link.icon}
        </svg>
        <span>{link.label}</span>
      </a>
    {/each}

    <div class="sidebar-bottom">
      <div class="appearance">
        <div class="appearance-label">Giao diện</div>
        <div class="segmented">
          {#each appearanceOptions as option (option.id)}
            <button
              class:active={themePref === option.id}
              onclick={() => applyTheme(option.id)}
              aria-pressed={themePref === option.id}
            >
              {option.label}
            </button>
          {/each}
        </div>
      </div>

      <div class="sidebar-foot">
        {#if app.status}
          <div title={app.status.dbPath}><strong>DB</strong> {app.status.dbPath}</div>
          <div style="margin-top:6px">
            {app.status.ledgerName} · thiết bị {app.status.deviceId.slice(0, 8)}…
          </div>
        {:else if app.loading}
          Đang mở cơ sở dữ liệu…
        {:else}
          Không mở được DB
        {/if}
      </div>
    </div>
  </aside>

  <main class="main">
    <div class="topbar">
      <h1>{links.find((link) => link.href === page.url.pathname)?.label ?? 'Flowly'}</h1>
      <div class="chips">
        {#if app.preview}
          <span class="chip"><i class="dot"></i>Xem trước</span>
        {/if}
        {#if app.status}
          {#if app.status.cipher}
            <span class="chip"><i class="dot ok"></i>SQLCipher <strong>{app.status.cipher}</strong></span>
          {:else}
            <span class="chip"><i class="dot warn"></i>DB không mã hóa</span>
          {/if}
          <span class="chip">
            <i class="dot {app.status.pendingCount > 0 ? 'warn' : ''}"></i>
            Chờ duyệt <strong>{app.status.pendingCount}</strong>
          </span>
          {#if app.status.backupStale}
            <span class="chip"><i class="dot warn"></i>Backup <strong>chưa có / đã cũ</strong></span>
          {:else}
            <span class="chip"><i class="dot ok"></i>Backup trong 7 ngày</span>
          {/if}
        {:else if app.loading}
          <span class="chip"><i class="dot"></i>Đang tải…</span>
        {/if}
      </div>
    </div>

    {#if app.preview}
      <div class="banner">
        Đây là chế độ xem trước giao diện trong trình duyệt với dữ liệu mẫu. Các
        thao tác ghi cần app Tauri (SQLCipher + WebView2).
      </div>
    {/if}

    {#if app.reminder?.pending}
      <div class="banner weekly-reminder" role="status" aria-live="polite">
        <div class="weekly-text">
          <strong>Báo cáo cuối tuần đã sẵn sàng</strong>
          {app.reminder.weekLabel} · thứ 7 {app.reminder.reportDate.slice(8)}/{app.reminder.reportDate.slice(5, 7)}
          <div class="weekly-numbers">
            Tiền vào {formatMoney(app.reminder.inflowMinor, app.reminder.currency)} · Tiền ra
            {formatMoney(app.reminder.outflowMinor, app.reminder.currency)} · Ròng
            {formatMoney(app.reminder.netMinor, app.reminder.currency)} · {app.reminder
              .transactionCount} giao dịch
          </div>
        </div>
        <div class="weekly-actions">
          <a class="btn weekly-btn" href="/report#nguon-tien" data-sveltekit-preload-data="off">Xem báo cáo</a>
          <button
            class="btn secondary weekly-btn"
            type="button"
            onclick={() => app.acknowledgeReminder()}
          >
            Đã xem
          </button>
        </div>
      </div>
    {/if}

    {#if app.error}
      <div class="banner error">{app.error}</div>
    {/if}

    {@render children()}
  </main>
</div>

<style>
  .weekly-reminder {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px 16px;
    flex-wrap: wrap;
    background: var(--brand-soft);
    color: var(--ink);
    border-color: color-mix(in srgb, var(--brand) 35%, transparent);
  }
  .weekly-text {
    min-width: 220px;
  }
  .weekly-text strong {
    display: block;
    color: var(--brand-strong);
    margin-bottom: 2px;
  }
  .weekly-numbers {
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .weekly-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .weekly-btn {
    height: 28px;
    padding: 0 12px;
    font-size: 12.5px;
  }
</style>
