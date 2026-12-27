<script lang="ts">
  import { onMount } from 'svelte';
  import {
    addCategory,
    archiveAccount,
    deleteCategory,
    isTauri,
    listAccounts,
    listCategories,
    updateAccount,
    updateCategory
  } from '$lib/backend';
  import DateField from '$lib/DateField.svelte';
  import { accountTypeLabel, currencyExponent, formatMoney } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type { AccountDto, CategoryDto } from '$lib/types';

  type ScopeValue = 'shared' | 'personal' | 'business';

  let accounts = $state<AccountDto[]>([]);
  let categories = $state<CategoryDto[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // Account edit form
  let accEditingId = $state<string | null>(null);
  let accName = $state('');
  let accType = $state('bank');
  let accCurrency = $state('VND');
  let accOpening = $state('0');
  let accOpeningDate = $state('');
  let accInstitution = $state('');
  let accLast4 = $state('');
  let accFormError = $state<string | null>(null);

  // Category add/edit form
  let catEditingId = $state<string | null>(null);
  let catName = $state('');
  let catKind = $state<'expense' | 'income'>('expense');
  let catParentId = $state('');
  let catScope = $state<ScopeValue>('shared');
  let catFormError = $state<string | null>(null);

  const accountTypes = [
    { value: 'bank', label: 'Ngân hàng' },
    { value: 'ewallet', label: 'Ví điện tử' },
    { value: 'cash', label: 'Tiền mặt' },
    { value: 'credit_card', label: 'Thẻ tín dụng' },
    { value: 'savings', label: 'Tiết kiệm' }
  ];

  const categoryRows = $derived.by(() => {
    const rows: {
      category: CategoryDto;
      depth: number;
      childCount: number;
      parentName: string | null;
    }[] = [];
    for (const kind of ['expense', 'income'] as const) {
      const list = categories.filter((category) => category.kind === kind);
      const ids = new Set(list.map((category) => category.id));
      for (const root of list.filter((category) => !category.parentId || !ids.has(category.parentId))) {
        const children = list.filter((category) => category.parentId === root.id);
        rows.push({
          category: root,
          depth: 0,
          childCount: children.length,
          parentName: null
        });
        for (const child of children) {
          rows.push({
            category: child,
            depth: 1,
            childCount: 0,
            parentName: root.name
          });
        }
      }
    }
    return rows;
  });

  const catParentOptions = $derived(
    categories.filter(
      (category) =>
        category.kind === catKind && !category.parentId && category.id !== catEditingId
    )
  );
  const catEditingChildren = $derived(
    catEditingId ? categories.filter((category) => category.parentId === catEditingId) : []
  );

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

  function scopeLabel(scope: string | null): string {
    if (scope === 'personal') return 'Cá nhân';
    if (scope === 'business') return 'Doanh nghiệp';
    return 'Dùng chung';
  }

  function requireTauri(): boolean {
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return false;
    }
    return true;
  }

  async function load() {
    loading = true;
    error = null;
    try {
      [accounts, categories] = await Promise.all([listAccounts(), listCategories()]);
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  function startEditAccount(account: AccountDto) {
    accEditingId = account.id;
    accName = account.name;
    accType = account.accountType;
    accCurrency = account.currency;
    accOpening = minorToInput(account.openingMinor, account.currency);
    accOpeningDate = account.openingDate || '';
    accInstitution = account.institution ?? '';
    accLast4 = account.last4 ?? '';
    accFormError = null;
    notice = null;
    document.getElementById('account-edit')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  }

  function resetAccountForm() {
    accEditingId = null;
    accName = '';
    accType = 'bank';
    accCurrency = 'VND';
    accOpening = '0';
    accOpeningDate = '';
    accInstitution = '';
    accLast4 = '';
    accFormError = null;
  }

  async function submitAccount(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    notice = null;
    accFormError = null;
    if (!requireTauri()) {
      accFormError = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    if (!accEditingId) return;
    if (!accName.trim()) {
      accFormError = 'Nhập tên tài khoản.';
      return;
    }
    if (!accOpening.trim()) {
      accFormError = 'Nhập số dư đầu kỳ.';
      return;
    }
    busy = true;
    try {
      await updateAccount({
        id: accEditingId,
        name: accName.trim(),
        accountType: accType,
        openingBalance: accOpening.trim(),
        openingDate: accOpeningDate || undefined,
        institution: accInstitution.trim() || undefined,
        last4: accLast4.trim() || undefined
      });
      notice = 'Đã cập nhật tài khoản. Loại tiền được giữ nguyên để không làm sai số dư lịch sử.';
      resetAccountForm();
      await load();
      await app.refreshStatus();
    } catch (err) {
      accFormError = message(err);
    } finally {
      busy = false;
    }
  }

  async function toggleArchive(account: AccountDto) {
    error = null;
    notice = null;
    if (!requireTauri()) return;
    const nextArchived = !account.archived;
    if (
      nextArchived &&
      !window.confirm(`Lưu trữ tài khoản “${account.name}”? Tài khoản sẽ ẩn khỏi form nhập mới.`)
    ) {
      return;
    }
    busy = true;
    try {
      await archiveAccount(account.id, nextArchived);
      notice = nextArchived
        ? `Đã lưu trữ ${account.name}.`
        : `Đã bỏ lưu trữ ${account.name}.`;
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  function resetCategoryForm() {
    catEditingId = null;
    catName = '';
    catKind = 'expense';
    catParentId = '';
    catScope = 'shared';
    catFormError = null;
  }

  function startEditCategory(category: CategoryDto) {
    catEditingId = category.id;
    catName = category.name;
    catKind = category.kind === 'income' ? 'income' : 'expense';
    catParentId = category.parentId ?? '';
    catScope = category.scope ?? 'shared';
    catFormError = null;
    notice = null;
    document.getElementById('category-form')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  }

  function onCatKindChange(event: Event) {
    catKind = (event.currentTarget as HTMLSelectElement).value === 'income' ? 'income' : 'expense';
    if (catParentId && !catParentOptions.some((category) => category.id === catParentId)) {
      catParentId = '';
    }
  }

  async function submitCategory(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    notice = null;
    catFormError = null;
    if (!requireTauri()) {
      catFormError = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    if (!catName.trim()) {
      catFormError = 'Nhập tên danh mục.';
      return;
    }
    busy = true;
    try {
      if (catEditingId) {
        await updateCategory({
          id: catEditingId,
          name: catName.trim(),
          kind: catKind,
          parentId: catParentId || undefined,
          scope: catScope
        });
        notice = 'Đã cập nhật danh mục.';
      } else {
        await addCategory({
          name: catName.trim(),
          kind: catKind,
          parentId: catParentId || undefined,
          scope: catScope
        });
        notice = 'Đã thêm danh mục mới.';
      }
      resetCategoryForm();
      await load();
    } catch (err) {
      catFormError = message(err);
    } finally {
      busy = false;
    }
  }

  async function removeCategory(category: CategoryDto) {
    error = null;
    notice = null;
    if (!requireTauri()) return;
    if (!window.confirm(`Xoá danh mục “${category.name}”?`)) return;
    busy = true;
    try {
      await deleteCategory(category.id);
      if (catEditingId === category.id) resetCategoryForm();
      notice = 'Đã xoá danh mục.';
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

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Tài khoản</h2>
      <div class="sub">
        Sửa tên, loại, số dư đầu kỳ và thông tin ngân hàng; lưu trữ tài khoản không còn dùng.
        Loại tiền không đổi được sau khi tạo để bảo toàn số dư lịch sử.
      </div>
    </div>
    <a class="btn secondary small" href="/">+ Thêm tài khoản ở Tổng quan</a>
  </div>

  {#if accEditingId}
    <form id="account-edit" class="edit-box" onsubmit={submitAccount}>
      <div class="row-flex" style="justify-content:space-between">
        <h3>Sửa tài khoản <span class="muted">· {accCurrency} (không đổi)</span></h3>
        <button class="btn secondary small" type="button" onclick={resetAccountForm} disabled={busy}>
          Đóng
        </button>
      </div>
      <div class="form-grid">
        <div class="field">
          <label for="acc-name">Tên tài khoản</label>
          <input id="acc-name" bind:value={accName} disabled={busy} />
        </div>
        <div class="field">
          <label for="acc-type">Loại tài khoản</label>
          <select id="acc-type" bind:value={accType} disabled={busy}>
            {#each accountTypes as type (type.value)}
              <option value={type.value}>{type.label}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="acc-currency">Loại tiền (cố định)</label>
          <input id="acc-currency" value={accCurrency} disabled />
        </div>
        <div class="field">
          <label for="acc-opening">Số dư đầu kỳ ({accCurrency})</label>
          <input id="acc-opening" bind:value={accOpening} disabled={busy} />
        </div>
        <div class="field">
          <label for="acc-opening-date">Ngày bắt đầu</label>
          <DateField id="acc-opening-date" bind:value={accOpeningDate} />
        </div>
        <div class="field">
          <label for="acc-institution">Ngân hàng / tổ chức</label>
          <input id="acc-institution" bind:value={accInstitution} placeholder="VD: MB Bank" disabled={busy} />
        </div>
        <div class="field">
          <label for="acc-last4">4 số cuối thẻ / tài khoản</label>
          <input id="acc-last4" bind:value={accLast4} maxlength="4" placeholder="1234" disabled={busy} />
        </div>
      </div>
      {#if accFormError}<div class="error-text">{accFormError}</div>{/if}
      <div class="actions">
        <button class="btn" type="submit" disabled={busy}>
          {busy ? 'Đang lưu…' : 'Lưu tài khoản'}
        </button>
        <button class="btn secondary" type="button" onclick={resetAccountForm} disabled={busy}>
          Huỷ
        </button>
      </div>
    </form>
  {/if}

  {#if loading}
    <div class="empty">Đang tải tài khoản…</div>
  {:else if accounts.length === 0}
    <div class="empty">Chưa có tài khoản. <a href="/">Tạo tài khoản ở Tổng quan →</a></div>
  {:else}
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th>Tên</th>
            <th>Loại</th>
            <th>Loại tiền</th>
            <th class="num">Số dư đầu kỳ</th>
            <th class="num">Số dư hiện tại</th>
            <th>Ngân hàng / 4 số cuối</th>
            <th>Trạng thái</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each accounts as account (account.id)}
            <tr class:archived-row={account.archived}>
              <td>
                <strong>{account.name}</strong>
                {#if account.pendingCount > 0}
                  <div class="muted" style="font-size:11.5px">{account.pendingCount} giao dịch chờ duyệt</div>
                {/if}
              </td>
              <td>{accountTypeLabel(account.accountType)}</td>
              <td>{account.currency}</td>
              <td class="num">{formatMoney(account.openingMinor, account.currency)}</td>
              <td class="num"><strong>{formatMoney(account.balanceMinor, account.currency)}</strong></td>
              <td class="muted">
                {account.institution ?? '—'}{#if account.last4} · ••••{account.last4}{/if}
              </td>
              <td>
                {#if account.archived}
                  <span class="badge pending">Đã lưu trữ</span>
                {:else}
                  <span class="badge confirmed">Đang dùng</span>
                {/if}
              </td>
              <td>
                <div class="row-actions">
                  <button class="btn secondary small" onclick={() => startEditAccount(account)} disabled={busy}>
                    Sửa
                  </button>
                  <button class="btn secondary small" onclick={() => toggleArchive(account)} disabled={busy}>
                    {account.archived ? 'Bỏ lưu trữ' : 'Lưu trữ'}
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

<section class="panel" id="category-form">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Danh mục</h2>
      <div class="sub">
        Hỗ trợ 2 cấp (cha → con). Chỉ xoá được danh mục không còn danh mục con, giao dịch,
        ngân sách, giao dịch định kỳ hay luật phân loại tham chiếu.
      </div>
    </div>
    <span class="badge confirmed">{categories.length} danh mục</span>
  </div>

  <form class="edit-box" onsubmit={submitCategory}>
    <div class="row-flex" style="justify-content:space-between">
      <h3>{catEditingId ? 'Sửa danh mục' : 'Thêm danh mục'}</h3>
      {#if catEditingId}
        <button class="btn secondary small" type="button" onclick={resetCategoryForm} disabled={busy}>
          Huỷ sửa
        </button>
      {/if}
    </div>
    <div class="form-grid">
      <div class="field">
        <label for="cat-name">Tên danh mục</label>
        <input id="cat-name" bind:value={catName} placeholder="VD: Cà phê" disabled={busy} />
      </div>
      <div class="field">
        <label for="cat-kind">Loại</label>
        <select
          id="cat-kind"
          value={catKind}
          onchange={onCatKindChange}
          disabled={busy || catEditingChildren.length > 0}
        >
          <option value="expense">Chi</option>
          <option value="income">Thu</option>
        </select>
      </div>
      <div class="field">
        <label for="cat-parent">Danh mục cha (tuỳ chọn)</label>
        <select
          id="cat-parent"
          bind:value={catParentId}
          disabled={busy || catEditingChildren.length > 0}
        >
          <option value="">— danh mục gốc —</option>
          {#each catParentOptions as category (category.id)}
            <option value={category.id}>{category.name}</option>
          {/each}
        </select>
      </div>
      <div class="field">
        <label for="cat-scope">Phạm vi sử dụng</label>
        <select id="cat-scope" bind:value={catScope} disabled={busy}>
          <option value="shared">Dùng chung</option>
          <option value="personal">Cá nhân</option>
          <option value="business">Doanh nghiệp</option>
        </select>
      </div>
    </div>
    {#if catEditingChildren.length > 0}
      <div class="sub" style="margin:8px 0 0">
        Danh mục đang có {catEditingChildren.length} danh mục con nên không đổi được loại hoặc
        chuyển thành danh mục con (giữ tối đa 2 cấp).
      </div>
    {/if}
    {#if catFormError}<div class="error-text">{catFormError}</div>{/if}
    <div class="actions">
      <button class="btn" type="submit" disabled={busy}>
        {busy ? 'Đang lưu…' : catEditingId ? 'Lưu danh mục' : 'Thêm danh mục'}
      </button>
    </div>
  </form>

  {#if loading}
    <div class="empty">Đang tải danh mục…</div>
  {:else if categoryRows.length === 0}
    <div class="empty">Chưa có danh mục nào.</div>
  {:else}
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th>Danh mục</th>
            <th>Loại</th>
            <th>Phạm vi</th>
            <th>Cấp</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each categoryRows as row (row.category.id)}
            <tr>
              <td>
                <span style={`padding-left:${row.depth * 18}px`}>
                  {#if row.depth > 0}<span class="muted">↳ </span>{/if}
                  <strong>{row.category.name}</strong>
                </span>
                {#if row.childCount > 0}
                  <span class="muted" style="font-size:11.5px"> · {row.childCount} danh mục con</span>
                {/if}
                {#if row.parentName}
                  <div class="muted" style="font-size:11.5px;padding-left:{row.depth * 18}px">
                    thuộc {row.parentName}
                  </div>
                {/if}
              </td>
              <td>
                <span class="badge" class:confirmed={row.category.kind === 'income'} class:pending={row.category.kind === 'expense'}>
                  {row.category.kind === 'income' ? 'Thu' : 'Chi'}
                </span>
              </td>
              <td>{scopeLabel(row.category.scope)}</td>
              <td class="muted">{row.depth === 0 ? 'Gốc' : 'Con'}</td>
              <td>
                <div class="row-actions">
                  <button class="btn secondary small" onclick={() => startEditCategory(row.category)} disabled={busy}>
                    Sửa
                  </button>
                  <button class="btn danger small" onclick={() => removeCategory(row.category)} disabled={busy}>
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
  .edit-box {
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--panel-2);
    padding: 14px;
    margin-bottom: 16px;
  }
  .edit-box h3 {
    margin: 0 0 10px;
    font-size: 13.5px;
    font-weight: 650;
  }
  .row-actions {
    display: flex;
    gap: 5px;
    flex-wrap: wrap;
    min-width: 120px;
  }
  .archived-row {
    opacity: 0.65;
  }
  .table-scroll {
    overflow-x: auto;
  }
  .table-scroll table {
    min-width: 760px;
  }
</style>
