<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { page } from '$app/state';
  import {
    confirmTransactions,
    deleteTransaction,
    getTransaction,
    isTauri,
    listAccounts,
    listCategories,
    mergeTransactions,
    searchTransactions,
    unmergeTransaction,
    updateTransaction
  } from '$lib/backend';
  import DateField from '$lib/DateField.svelte';
  import TxnDetails from '$lib/TxnDetails.svelte';
  import {
    currencyExponent,
    formatDate,
    formatDualSigned,
    fxRateToInput,
    parseFxRate
  } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type { AccountDto, CategoryDto, SearchTxnInput, TxnDto } from '$lib/types';

  type ScopeValue = '' | 'personal' | 'business';
  const PAGE_SIZE = 25;

  let accounts = $state<AccountDto[]>([]);
  let categories = $state<CategoryDto[]>([]);
  let rows = $state<TxnDto[]>([]);
  let total = $state(0);
  let pageNo = $state(1);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let text = $state('');
  let status = $state<'' | 'pending' | 'confirmed'>('');
  let accountId = $state('');
  let categoryId = $state('');
  let scope = $state<ScopeValue>('');
  let fromDate = $state('');
  let toDate = $state('');
  let uncategorized = $state(false);
  let hasImage = $state(false);
  let merged = $state(false);

  let mergeSurvivor = $state<TxnDto | null>(null);

  let editing = $state<TxnDto | null>(null);
  let editAccountId = $state('');
  let editAmount = $state('');
  let editDate = $state('');
  let editNote = $state('');
  let editCategoryId = $state('');
  let editScope = $state<ScopeValue>('');
  let editBusinessParty = $state('');
  let editInvoiceNumber = $state('');
  let editVat = $state('');
  let editReimbursable = $state(false);
  let editCurrency = $state('VND');
  let editFxRate = $state('');

  const totalPages = $derived(Math.max(1, Math.ceil(total / PAGE_SIZE)));
  const editAccount = $derived(accounts.find((account) => account.id === editAccountId));
  const editCurrencyChoices = $derived(
    editAccount?.currency === 'VND'
      ? ['VND', 'USD', 'CNY']
      : [editAccount?.currency ?? editCurrency]
  );
  const editNeedsFx = $derived(editCurrency !== 'VND');
  const liveAccounts = $derived(accounts.filter((account) => !account.archived));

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

  function buildQuery(nextPage: number): SearchTxnInput {
    return {
      text: text.trim() || undefined,
      status: status || undefined,
      accountId: accountId || undefined,
      categoryId: categoryId || undefined,
      uncategorized: uncategorized || undefined,
      scope: scope || undefined,
      fromDate: fromDate || undefined,
      toDate: toDate || undefined,
      hasImage: hasImage || undefined,
      merged: merged || undefined,
      limit: PAGE_SIZE,
      offset: (nextPage - 1) * PAGE_SIZE
    };
  }

  async function load(nextPage = pageNo) {
    loading = true;
    error = null;
    try {
      const result = await searchTransactions(buildQuery(nextPage));
      rows = result.rows;
      total = result.total;
      pageNo = nextPage;
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  async function applyFilters() {
    mergeSurvivor = null;
    await load(1);
  }

  async function resetFilters() {
    text = '';
    status = '';
    accountId = '';
    categoryId = '';
    scope = '';
    fromDate = '';
    toDate = '';
    uncategorized = false;
    hasImage = false;
    merged = false;
    mergeSurvivor = null;
    await load(1);
  }

  async function reloadAfterChange() {
    if (rows.length === 1 && pageNo > 1) {
      await load(pageNo - 1);
    } else {
      await load(pageNo);
    }
    await app.refreshStatus();
  }

  function requireTauri(): boolean {
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return false;
    }
    return true;
  }

  async function confirmRow(txn: TxnDto) {
    if (!requireTauri()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const count = await confirmTransactions([txn.id]);
      notice = `Đã duyệt ${count} giao dịch. Số dư đã cập nhật.`;
      mergeSurvivor = null;
      await reloadAfterChange();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function removeRow(txn: TxnDto) {
    if (!requireTauri()) return;
    if (!window.confirm('Xoá mềm giao dịch này? Giao dịch vẫn còn trong backup.')) return;
    busy = true;
    error = null;
    notice = null;
    try {
      await deleteTransaction(txn.id);
      if (editing?.id === txn.id) editing = null;
      notice = 'Đã xoá mềm giao dịch.';
      await reloadAfterChange();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  function startMerge(txn: TxnDto) {
    mergeSurvivor = txn;
    notice = `Đang gộp vào “${txn.note || formatDate(txn.occurredDate)}”. Bấm “Gộp vào đây” ở giao dịch cần gộp thêm.`;
    error = null;
  }

  async function mergeInto(target: TxnDto) {
    if (!mergeSurvivor) return;
    if (!requireTauri()) return;
    if (mergeSurvivor.id === target.id) return;
    busy = true;
    error = null;
    notice = null;
    try {
      await mergeTransactions(mergeSurvivor.id, target.id);
      notice = 'Đã gộp giao dịch. Bản ghi bị gộp vẫn xem lại được ở bộ lọc “Đã gộp”.';
      mergeSurvivor = null;
      await reloadAfterChange();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function undoMerge(txn: TxnDto) {
    if (!requireTauri()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      await unmergeTransaction(txn.id);
      notice = 'Đã hoàn tác gộp — giao dịch này sống lại trong danh sách.';
      await reloadAfterChange();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function openEdit(txn: TxnDto) {
    error = null;
    notice = null;
    editing = txn;
    editAccountId = txn.accountId;
    editAmount = minorToInput(txn.amountMinor, txn.currency);
    editDate = txn.occurredDate;
    editNote = txn.note ?? '';
    editCategoryId = txn.categoryId ?? '';
    editScope = txn.scope ?? '';
    editBusinessParty = txn.businessParty ?? '';
    editInvoiceNumber = txn.invoiceNumber ?? '';
    editVat = txn.vatMinor != null ? minorToInput(txn.vatMinor, txn.currency) : '';
    editReimbursable = txn.reimbursable;
    editCurrency = txn.currency;
    editFxRate =
      txn.fxRateNum != null && txn.fxRateDen != null
        ? fxRateToInput({ num: txn.fxRateNum, den: txn.fxRateDen })
        : '';
    mergeSurvivor = null;
    await tick();
    document.getElementById('txn-edit')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  }

  function onEditAccountChange(event: Event) {
    editAccountId = (event.currentTarget as HTMLSelectElement).value;
    const account = accounts.find((item) => item.id === editAccountId);
    const code = account?.currency ?? 'VND';
    const choices = code === 'VND' ? ['VND', 'USD', 'CNY'] : [code];
    if (!choices.includes(editCurrency)) {
      editCurrency = choices[0];
      editFxRate = '';
    }
  }

  async function submitEdit(event: SubmitEvent) {
    event.preventDefault();
    if (!editing || !requireTauri()) return;
    if (!editAccountId) {
      error = 'Chọn tài khoản.';
      return;
    }
    if (!editAmount.trim()) {
      error = 'Nhập số tiền (ví dụ -45.000).';
      return;
    }
    if (!editDate) {
      error = 'Chọn ngày giao dịch.';
      return;
    }
    if (editNeedsFx && !parseFxRate(editFxRate)) {
      error = `Nhập tỷ giá VND cho 1 ${editCurrency} (ví dụ 25400).`;
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      await updateTransaction({
        id: editing.id,
        accountId: editAccountId,
        amount: editAmount.trim(),
        date: editDate,
        note: editNote.trim(),
        categoryId: editCategoryId || undefined,
        scope: editScope,
        businessParty: editScope === 'business' ? editBusinessParty.trim() : undefined,
        invoiceNumber: editScope === 'business' ? editInvoiceNumber.trim() : undefined,
        vat: editScope === 'business' && editVat.trim() ? editVat.trim() : undefined,
        reimbursable: editScope === 'business' && editReimbursable,
        currency: editCurrency,
        fxRate: editNeedsFx ? editFxRate.trim() : undefined
      });
      editing = null;
      notice = 'Đã lưu thay đổi giao dịch.';
      await reloadAfterChange();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function init() {
    try {
      [accounts, categories] = await Promise.all([listAccounts(), listCategories()]);
    } catch (err) {
      error = message(err);
    }
    await load(1);
    const editId = page.url.searchParams.get('edit');
    if (editId) {
      try {
        const txn = await getTransaction(editId);
        await openEdit(txn);
      } catch (err) {
        error = message(err);
      }
    }
  }

  onMount(init);
</script>

{#if notice}<div class="banner success">{notice}</div>{/if}
{#if error}<div class="banner error">{error}</div>{/if}

{#if editing}
  <section class="panel" id="txn-edit">
    <div class="row-flex" style="justify-content:space-between">
      <div>
        <h2>Sửa giao dịch</h2>
        <div class="sub">
          Cập nhật đầy đủ thông tin; hệ thống tự tính lại số quy đổi VND và lưu tỷ giá.
        </div>
      </div>
      <button class="btn secondary small" type="button" onclick={() => (editing = null)}>
        Đóng
      </button>
    </div>
    <form onsubmit={submitEdit}>
      <div class="form-grid">
        <div class="field">
          <label for="edit-account">Tài khoản</label>
          <select
            id="edit-account"
            value={editAccountId}
            onchange={onEditAccountChange}
            disabled={busy}
          >
            {#each liveAccounts as account (account.id)}
              <option value={account.id}>
                {account.name} ({account.currency})
              </option>
            {/each}
            {#if !liveAccounts.some((account) => account.id === editAccountId)}
              {#each accounts.filter((account) => account.id === editAccountId) as account (account.id)}
                <option value={account.id}>
                  {account.name} ({account.currency}) — đã lưu trữ
                </option>
              {/each}
            {/if}
          </select>
        </div>
        <div class="field">
          <label for="edit-amount">Số tiền (âm = chi, dương = thu)</label>
          <input id="edit-amount" bind:value={editAmount} placeholder="-45.000" disabled={busy} />
        </div>
        <div class="field">
          <label for="edit-date">Ngày</label>
          <DateField id="edit-date" bind:value={editDate} />
        </div>
        <div class="field">
          <label for="edit-currency">Loại tiền</label>
          <select id="edit-currency" bind:value={editCurrency} disabled={busy}>
            {#each editCurrencyChoices as code (code)}
              <option value={code}>{code}</option>
            {/each}
          </select>
        </div>
        {#if editNeedsFx}
          <div class="field">
            <label for="edit-fx">Tỷ giá VND / 1 {editCurrency}</label>
            <input id="edit-fx" bind:value={editFxRate} placeholder="25400" disabled={busy} />
          </div>
        {/if}
        <div class="field" style="grid-column:span 2">
          <label for="edit-note">Nội dung</label>
          <input id="edit-note" bind:value={editNote} placeholder="VD: Ăn trưa" disabled={busy} />
        </div>
        <div class="field">
          <label for="edit-scope">Phân loại</label>
          <select id="edit-scope" bind:value={editScope} disabled={busy}>
            <option value="">Chưa phân loại</option>
            <option value="personal">Cá nhân</option>
            <option value="business">Doanh nghiệp</option>
          </select>
        </div>
        <div class="field">
          <label for="edit-category">Danh mục</label>
          <select id="edit-category" bind:value={editCategoryId} disabled={busy}>
            <option value="">— không danh mục —</option>
            {#each categories as category (category.id)}
              <option value={category.id}>
                {category.name} ({category.kind === 'income' ? 'thu' : 'chi'})
              </option>
            {/each}
          </select>
        </div>
        {#if editScope === 'business'}
          <div class="field">
            <label for="edit-party">Nhà cung cấp / đối tác</label>
            <input id="edit-party" bind:value={editBusinessParty} disabled={busy} />
          </div>
          <div class="field">
            <label for="edit-invoice">Số hóa đơn</label>
            <input id="edit-invoice" bind:value={editInvoiceNumber} disabled={busy} />
          </div>
          <div class="field">
            <label for="edit-vat">VAT ({editCurrency})</label>
            <input id="edit-vat" bind:value={editVat} placeholder="0" disabled={busy} />
          </div>
          <div class="field checkbox">
            <input id="edit-reimbursable" type="checkbox" bind:checked={editReimbursable} disabled={busy} />
            <label for="edit-reimbursable">Cần hoàn ứng</label>
          </div>
        {/if}
      </div>
      <div class="actions">
        <button class="btn" type="submit" disabled={busy}>
          {busy ? 'Đang lưu…' : 'Lưu thay đổi'}
        </button>
        <button class="btn secondary" type="button" onclick={() => (editing = null)} disabled={busy}>
          Huỷ
        </button>
        <span class="muted" style="font-size:12px">
          Chi tiết hóa đơn / ảnh gốc đã lưu được giữ nguyên.
        </span>
      </div>
    </form>
  </section>
{/if}

<section class="panel">
  <div class="row-flex" style="justify-content:space-between;align-items:flex-start">
    <div>
      <h2>Giao dịch</h2>
      <div class="sub">
        Tìm kiếm, lọc, sửa, xoá, duyệt, gộp trùng và xem lại hóa đơn / ảnh giao dịch.
      </div>
    </div>
    <span class="badge confirmed">{total} giao dịch khớp</span>
  </div>

  <form class="filter-grid" onsubmit={(event) => { event.preventDefault(); void applyFilters(); }}>
    <div class="field filter-wide">
      <label for="txn-q">Tìm kiếm</label>
      <input
        id="txn-q"
        bind:value={text}
        placeholder="Nội dung, đối tác, số HĐ, danh mục, tài khoản…"
        disabled={busy}
      />
    </div>
    <div class="field">
      <label for="txn-status">Trạng thái</label>
      <select id="txn-status" bind:value={status} disabled={busy}>
        <option value="">Tất cả</option>
        <option value="confirmed">Đã duyệt</option>
        <option value="pending">Chờ duyệt</option>
      </select>
    </div>
    <div class="field">
      <label for="txn-account">Tài khoản</label>
      <select id="txn-account" bind:value={accountId} disabled={busy}>
        <option value="">Tất cả</option>
        {#each accounts as account (account.id)}
          <option value={account.id}>{account.name} ({account.currency})</option>
        {/each}
      </select>
    </div>
    <div class="field">
      <label for="txn-category">Danh mục</label>
      <select id="txn-category" bind:value={categoryId} disabled={busy}>
        <option value="">Tất cả</option>
        {#each categories as category (category.id)}
          <option value={category.id}>{category.name}</option>
        {/each}
      </select>
    </div>
    <div class="field">
      <label for="txn-scope">Phân loại</label>
      <select id="txn-scope" bind:value={scope} disabled={busy}>
        <option value="">Tất cả</option>
        <option value="personal">Cá nhân</option>
        <option value="business">Doanh nghiệp</option>
      </select>
    </div>
    <div class="field">
      <label for="txn-from">Từ ngày</label>
      <DateField id="txn-from" bind:value={fromDate} />
    </div>
    <div class="field">
      <label for="txn-to">Đến ngày</label>
      <DateField id="txn-to" bind:value={toDate} />
    </div>
    <div class="field checkbox">
      <input id="txn-uncat" type="checkbox" bind:checked={uncategorized} disabled={busy || merged} />
      <label for="txn-uncat">Chưa phân loại</label>
    </div>
    <div class="field checkbox">
      <input id="txn-img" type="checkbox" bind:checked={hasImage} disabled={busy || merged} />
      <label for="txn-img">Có ảnh hóa đơn</label>
    </div>
    <div class="field checkbox">
      <input id="txn-merged" type="checkbox" bind:checked={merged} disabled={busy} />
      <label for="txn-merged">Đã gộp</label>
    </div>
    <div class="row-flex filter-actions">
      <button class="btn" type="submit" disabled={busy || loading}>Lọc</button>
      <button class="btn secondary" type="button" onclick={resetFilters} disabled={busy || loading}>
        Đặt lại
      </button>
    </div>
  </form>

  {#if mergeSurvivor}
    <div class="banner merge-banner">
      Đang gộp vào <strong>{mergeSurvivor.note || formatDate(mergeSurvivor.occurredDate)}</strong>
      ({formatDualSigned(mergeSurvivor.amountMinor, mergeSurvivor.currency, mergeSurvivor.baseAmountMinor)}).
      Bấm “Gộp vào đây” ở dòng cần gộp thêm.
      <button class="btn secondary small" type="button" onclick={() => (mergeSurvivor = null)}>
        Huỷ gộp
      </button>
    </div>
  {/if}

  {#if loading}
    <div class="empty">Đang tải giao dịch…</div>
  {:else if rows.length === 0}
    <div class="empty">Không có giao dịch nào khớp bộ lọc.</div>
  {:else}
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th>Ngày</th>
            <th>Nội dung / hóa đơn</th>
            <th>Tài khoản</th>
            <th>Phân loại</th>
            <th class="num">Số tiền</th>
            <th>Trạng thái</th>
            <th>Thao tác</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as txn (txn.id)}
            <tr class:merge-target={mergeSurvivor && mergeSurvivor.id !== txn.id}>
              <td class="muted nowrap">{formatDate(txn.occurredDate)}</td>
              <td>
                <strong>{txn.note || '(không ghi chú)'}</strong>
                {#if txn.flag}<span class="badge flag" style="margin-left:6px">{txn.flag}</span>{/if}
                {#if txn.transferGroupId}
                  <span class="badge" style="margin-left:6px">Chuyển khoản nội bộ</span>
                {/if}
                {#if txn.businessParty || txn.invoiceNumber}
                  <div class="muted" style="font-size:11.5px">
                    {txn.businessParty ?? ''}{txn.businessParty && txn.invoiceNumber ? ' · ' : ''}{txn.invoiceNumber
                      ? `HĐ ${txn.invoiceNumber}`
                      : ''}
                  </div>
                {/if}
                <TxnDetails
                  details={txn.details}
                  currency={txn.currency}
                  transactionId={txn.id}
                  hasReceiptImage={txn.hasReceiptImage}
                />
              </td>
              <td class="muted">{txn.accountName}</td>
              <td>
                {txn.category ?? '—'}
                {#if txn.scope}
                  <div style="margin-top:3px">
                    <span class="badge scope-{txn.scope}">
                      {txn.scope === 'business' ? 'Doanh nghiệp' : 'Cá nhân'}
                    </span>
                  </div>
                {/if}
              </td>
              <td class="num" class:neg={txn.amountMinor < 0} class:pos={txn.amountMinor > 0}>
                {formatDualSigned(txn.amountMinor, txn.currency, txn.baseAmountMinor)}
              </td>
              <td>
                {#if txn.status === 'confirmed'}
                  <span class="badge confirmed">Đã duyệt</span>
                {:else}
                  <span class="badge pending">Chờ duyệt</span>
                {/if}
              </td>
              <td>
                <div class="row-actions">
                  {#if merged}
                    <button class="btn secondary small" onclick={() => undoMerge(txn)} disabled={busy}>
                      Hoàn tác gộp
                    </button>
                  {:else if txn.transferGroupId}
                    <a class="btn secondary small" href="/transfer">Chuyển khoản</a>
                  {:else if mergeSurvivor}
                    {#if mergeSurvivor.id === txn.id}
                      <span class="muted">Đích gộp</span>
                    {:else}
                      <button class="btn small" onclick={() => mergeInto(txn)} disabled={busy}>
                        Gộp vào đây
                      </button>
                    {/if}
                  {:else}
                    {#if txn.status === 'pending'}
                      <button class="btn small" onclick={() => confirmRow(txn)} disabled={busy}>
                        Duyệt
                      </button>
                    {/if}
                    <button class="btn secondary small" onclick={() => openEdit(txn)} disabled={busy}>
                      Sửa
                    </button>
                    <button class="btn secondary small" onclick={() => startMerge(txn)} disabled={busy}>
                      Gộp
                    </button>
                    <button class="btn danger small" onclick={() => removeRow(txn)} disabled={busy}>
                      Xoá
                    </button>
                  {/if}
                </div>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    <div class="pager">
      <span class="muted">
        Trang {pageNo} / {totalPages} · {total} giao dịch
      </span>
      <div class="row-flex" style="flex:none">
        <button
          class="btn secondary small"
          onclick={() => load(pageNo - 1)}
          disabled={busy || loading || pageNo <= 1}
        >
          ‹ Trước
        </button>
        <button
          class="btn secondary small"
          onclick={() => load(pageNo + 1)}
          disabled={busy || loading || pageNo >= totalPages}
        >
          Sau ›
        </button>
      </div>
    </div>
  {/if}
</section>

<style>
  .filter-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 12px;
    align-items: end;
    margin-bottom: 16px;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--panel-2);
  }
  .filter-wide {
    grid-column: span 2;
  }
  .filter-actions {
    grid-column: span 2;
  }
  .filter-actions .btn {
    flex: none;
  }
  .filter-grid .field.checkbox {
    padding-top: 0;
    min-height: 32px;
  }
  .merge-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .merge-target td {
    background: color-mix(in srgb, var(--brand-soft) 55%, transparent);
  }
  .row-actions {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
    min-width: 150px;
  }
  .table-scroll {
    overflow-x: auto;
  }
  .table-scroll table {
    min-width: 900px;
  }
  .pager {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin-top: 12px;
    font-size: 12.5px;
  }
  @media (max-width: 900px) {
    .filter-wide,
    .filter-actions {
      grid-column: auto;
    }
  }
</style>
