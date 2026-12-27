<script lang="ts">
  import { onMount } from 'svelte';
  import {
    deleteRecurring,
    isTauri,
    listAccounts,
    listCategories,
    listRecurring,
    postDueRecurring,
    saveRecurring,
    setRecurringStatus
  } from '$lib/backend';
  import DateField from '$lib/DateField.svelte';
  import { currencyExponent, formatDate, formatMoney, todayIso } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type { AccountDto, CategoryDto, RecurringDto } from '$lib/types';

  const presets = [
    { value: 'FREQ=MONTHLY;INTERVAL=1', label: 'Hằng tháng' },
    { value: 'FREQ=WEEKLY;INTERVAL=1', label: 'Hằng tuần' },
    { value: 'FREQ=WEEKLY;INTERVAL=2', label: '2 tuần một lần' },
    { value: 'FREQ=MONTHLY;INTERVAL=3', label: '3 tháng một lần' },
    { value: 'FREQ=YEARLY;INTERVAL=1', label: 'Hằng năm' },
    { value: 'FREQ=DAILY;INTERVAL=1', label: 'Hằng ngày' }
  ];

  let accounts = $state<AccountDto[]>([]);
  let categories = $state<CategoryDto[]>([]);
  let rules = $state<RecurringDto[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let editingId = $state<string | null>(null);
  let name = $state('');
  let accountId = $state('');
  let categoryId = $state('');
  let amount = $state('');
  let rrule = $state('FREQ=MONTHLY;INTERVAL=1');
  let nextDue = $state(todayIso());
  let formError = $state<string | null>(null);

  const liveAccounts = $derived(accounts.filter((account) => !account.archived));
  const selectedAccount = $derived(accounts.find((account) => account.id === accountId));
  const dueCount = $derived(rules.filter((rule) => rule.due).length);

  function minorToInput(minor: number, currency: string): string {
    const exponent = currencyExponent(currency);
    const sign = minor < 0 ? '-' : '';
    const abs = Math.abs(minor);
    if (exponent === 0) return `${sign}${abs}`;
    const factor = 10 ** exponent;
    const whole = Math.floor(abs / factor);
    const frac = String(abs % factor).padStart(exponent, '0');
    return `${sign}${whole}.${frac}`;
  }

  function rruleLabel(value: string): string {
    const preset = presets.find((item) => item.value === value.toUpperCase());
    if (preset) return preset.label;
    const parts = new Map(
      value
        .toUpperCase()
        .split(';')
        .map((token) => token.split('='))
        .filter((pair) => pair.length === 2)
        .map(([key, val]) => [key.trim(), val.trim()] as const)
    );
    const freq = parts.get('FREQ') ?? '?';
    const interval = Number(parts.get('INTERVAL') ?? '1') || 1;
    const units: Record<string, string> = {
      DAILY: 'ngày',
      WEEKLY: 'tuần',
      MONTHLY: 'tháng',
      YEARLY: 'năm'
    };
    return interval === 1
      ? `Mỗi ${units[freq] ?? freq.toLowerCase()}`
      : `Mỗi ${interval} ${units[freq] ?? freq.toLowerCase()}`;
  }

  function statusLabel(status: string): string {
    switch (status) {
      case 'active':
        return 'Đang chạy';
      case 'paused':
        return 'Tạm dừng';
      case 'ended':
        return 'Đã kết thúc';
      default:
        return status;
    }
  }

  async function load() {
    loading = true;
    error = null;
    try {
      [accounts, categories, rules] = await Promise.all([
        listAccounts(),
        listCategories(),
        listRecurring()
      ]);
      if (!accountId || !accounts.some((account) => account.id === accountId)) {
        accountId = liveAccounts[0]?.id ?? '';
      }
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  function resetForm() {
    editingId = null;
    name = '';
    categoryId = '';
    amount = '';
    rrule = 'FREQ=MONTHLY;INTERVAL=1';
    nextDue = todayIso();
    formError = null;
  }

  function startEdit(rule: RecurringDto) {
    editingId = rule.id;
    name = rule.name;
    accountId = rule.accountId;
    categoryId = rule.categoryId ?? '';
    amount = minorToInput(rule.amountMinor, rule.currency);
    rrule = rule.rrule;
    nextDue = rule.nextDue;
    formError = null;
    notice = null;
    document.getElementById('recurring-form')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    notice = null;
    formError = null;
    if (!isTauri) {
      formError = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    if (!name.trim()) {
      formError = 'Nhập tên giao dịch định kỳ.';
      return;
    }
    if (!accountId) {
      formError = 'Chọn tài khoản.';
      return;
    }
    if (!amount.trim()) {
      formError = 'Nhập số tiền (âm = chi, dương = thu).';
      return;
    }
    if (!rrule.trim()) {
      formError = 'Chọn hoặc nhập quy tắc định kỳ.';
      return;
    }
    if (!nextDue) {
      formError = 'Chọn ngày đến hạn kế tiếp.';
      return;
    }
    busy = true;
    try {
      await saveRecurring({
        id: editingId ?? undefined,
        name: name.trim(),
        accountId,
        categoryId: categoryId || undefined,
        amount: amount.trim(),
        rrule: rrule.trim(),
        nextDue
      });
      notice = editingId
        ? 'Đã cập nhật giao dịch định kỳ.'
        : 'Đã tạo giao dịch định kỳ. Kỳ đến hạn sẽ được tạo thành giao dịch chờ duyệt.';
      resetForm();
      await load();
    } catch (err) {
      formError = message(err);
    } finally {
      busy = false;
    }
  }

  async function postDue() {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    busy = true;
    try {
      const result = await postDueRecurring(todayIso());
      notice =
        result.created === 0
          ? 'Không có kỳ định kỳ nào đến hạn hôm nay.'
          : `Đã tạo ${result.created} giao dịch chờ duyệt từ quy tắc định kỳ. Vào Duyệt & phân loại để kiểm tra.`;
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function changeStatus(rule: RecurringDto, status: 'active' | 'paused' | 'ended') {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    busy = true;
    try {
      await setRecurringStatus(rule.id, status);
      notice = `Đã chuyển “${rule.name}” sang ${statusLabel(status).toLowerCase()}.`;
      await load();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function remove(rule: RecurringDto) {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    if (!window.confirm(`Xoá quy tắc định kỳ “${rule.name}”? Các giao dịch đã tạo vẫn giữ nguyên.`)) {
      return;
    }
    busy = true;
    try {
      await deleteRecurring(rule.id);
      if (editingId === rule.id) resetForm();
      notice = 'Đã xoá quy tắc định kỳ.';
      await load();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  onMount(load);
</script>

{#if notice}<div class="banner success">{notice}</div>{/if}
{#if error}<div class="banner error">{error}</div>{/if}

<section class="panel" id="recurring-form">
  <h2>{editingId ? 'Sửa giao dịch định kỳ' : 'Thêm giao dịch định kỳ'}</h2>
  <div class="sub">
    Quy tắc định kỳ (ví dụ tiền nhà, Netflix, lương) chỉ tạo giao dịch ở trạng thái
    <strong>Chờ duyệt</strong> để bạn kiểm tra trước khi tính vào số dư. Hỗ trợ quy tắc đơn giản
    <code>FREQ=DAILY|WEEKLY|MONTHLY|YEARLY;INTERVAL=n</code>; tài khoản ngoại tệ chưa hỗ trợ.
  </div>

  {#if loading}
    <div class="empty">Đang tải dữ liệu…</div>
  {:else if liveAccounts.length === 0}
    <div class="empty">Chưa có tài khoản đang dùng. <a href="/manage">Tạo tài khoản trước →</a></div>
  {:else}
    <form onsubmit={submit}>
      <div class="form-grid">
        <div class="field" style="grid-column:span 2">
          <label for="rec-name">Tên giao dịch</label>
          <input id="rec-name" bind:value={name} placeholder="VD: Tiền nhà, Netflix, Lương" disabled={busy} />
        </div>
        <div class="field">
          <label for="rec-account">Tài khoản</label>
          <select id="rec-account" bind:value={accountId} disabled={busy}>
            {#each liveAccounts as account (account.id)}
              <option value={account.id}>
                {account.name} · {account.currency}
              </option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="rec-category">Danh mục</label>
          <select id="rec-category" bind:value={categoryId} disabled={busy}>
            <option value="">— không danh mục —</option>
            {#each categories as category (category.id)}
              <option value={category.id}>
                {category.name} ({category.kind === 'income' ? 'thu' : 'chi'})
              </option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="rec-amount">
            Số tiền ({selectedAccount?.currency ?? 'VND'}, âm = chi)
          </label>
          <input id="rec-amount" bind:value={amount} placeholder="VD: -4500000" disabled={busy} />
        </div>
        <div class="field">
          <label for="rec-next">Ngày đến hạn kế tiếp</label>
          <DateField id="rec-next" bind:value={nextDue} />
        </div>
        <div class="field" style="grid-column:span 2">
          <label for="rec-rule">Quy tắc lặp</label>
          <input
            id="rec-rule"
            bind:value={rrule}
            list="rrule-presets"
            placeholder="FREQ=MONTHLY;INTERVAL=1"
            disabled={busy}
          />
          <datalist id="rrule-presets">
            {#each presets as preset (preset.value)}
              <option value={preset.value}>{preset.label}</option>
            {/each}
          </datalist>
          <span class="muted" style="font-size:12px">{rruleLabel(rrule)}</span>
        </div>
      </div>
      <div class="preset-row">
        {#each presets as preset (preset.value)}
          <button
            class="btn secondary small"
            type="button"
            onclick={() => (rrule = preset.value)}
            disabled={busy}
          >
            {preset.label}
          </button>
        {/each}
      </div>
      {#if formError}<div class="error-text">{formError}</div>{/if}
      <div class="actions">
        <button class="btn" type="submit" disabled={busy}>
          {busy ? 'Đang lưu…' : editingId ? 'Lưu thay đổi' : 'Thêm định kỳ'}
        </button>
        {#if editingId}
          <button class="btn secondary" type="button" onclick={resetForm} disabled={busy}>
            Huỷ sửa
          </button>
        {/if}
      </div>
    </form>
  {/if}
</section>

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Giao dịch định kỳ</h2>
      <div class="sub">
        Hôm nay là {formatDate(todayIso())}. Bấm ghi nhận để tạo các kỳ đã đến hạn (mỗi quy tắc
        tối đa 24 kỳ một lần) dưới dạng chờ duyệt.
      </div>
    </div>
    <div class="row-flex" style="flex:none">
      {#if dueCount > 0}
        <span class="badge pending">{dueCount} đến hạn</span>
      {/if}
      <button class="btn" onclick={postDue} disabled={busy || loading}>
        {busy ? 'Đang xử lý…' : 'Ghi nhận kỳ đến hạn'}
      </button>
    </div>
  </div>

  {#if loading}
    <div class="empty">Đang tải giao dịch định kỳ…</div>
  {:else if rules.length === 0}
    <div class="empty">Chưa có giao dịch định kỳ nào.</div>
  {:else}
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th>Tên</th>
            <th>Tài khoản</th>
            <th>Danh mục</th>
            <th class="num">Số tiền</th>
            <th>Quy tắc</th>
            <th>Kỳ kế tiếp</th>
            <th>Trạng thái</th>
            <th>Thao tác</th>
          </tr>
        </thead>
        <tbody>
          {#each rules as rule (rule.id)}
            <tr>
              <td>
                <strong>{rule.name}</strong>
                {#if rule.due}
                  <span class="badge pending" style="margin-left:6px">Đến hạn</span>
                {/if}
              </td>
              <td class="muted">{rule.accountName}</td>
              <td class="muted">{rule.categoryName ?? '—'}</td>
              <td class="num" class:neg={rule.amountMinor < 0} class:pos={rule.amountMinor > 0}>
                {formatMoney(rule.amountMinor, rule.currency)}
              </td>
              <td title={rule.rrule}>{rruleLabel(rule.rrule)}</td>
              <td class="nowrap">{formatDate(rule.nextDue)}</td>
              <td>
                <span
                  class="badge"
                  class:confirmed={rule.status === 'active'}
                  class:pending={rule.status === 'paused'}
                >
                  {statusLabel(rule.status)}
                </span>
              </td>
              <td>
                <div class="row-actions">
                  <button class="btn secondary small" onclick={() => startEdit(rule)} disabled={busy}>
                    Sửa
                  </button>
                  {#if rule.status === 'active'}
                    <button
                      class="btn secondary small"
                      onclick={() => changeStatus(rule, 'paused')}
                      disabled={busy}
                    >
                      Tạm dừng
                    </button>
                  {:else if rule.status === 'paused'}
                    <button
                      class="btn secondary small"
                      onclick={() => changeStatus(rule, 'active')}
                      disabled={busy}
                    >
                      Tiếp tục
                    </button>
                  {/if}
                  {#if rule.status !== 'ended'}
                    <button
                      class="btn secondary small"
                      onclick={() => changeStatus(rule, 'ended')}
                      disabled={busy}
                    >
                      Kết thúc
                    </button>
                  {/if}
                  <button class="btn danger small" onclick={() => remove(rule)} disabled={busy}>
                    Xoá
                  </button>
                </div>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>

<style>
  .preset-row {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: 12px;
  }
  .row-actions {
    display: flex;
    gap: 5px;
    flex-wrap: wrap;
    min-width: 160px;
  }
  .table-scroll {
    overflow-x: auto;
  }
  .table-scroll table {
    min-width: 980px;
  }
</style>
