<script lang="ts">
  import { onMount } from 'svelte';
  import {
    deleteBudget,
    isTauri,
    listBudgets,
    listCategories,
    saveBudget
  } from '$lib/backend';
  import { formatMoney, todayIso } from '$lib/format';
  import { message } from '$lib/state.svelte';
  import type { BudgetProgressDto, CategoryDto } from '$lib/types';

  let month = $state(todayIso().slice(0, 7));
  let budgets = $state<BudgetProgressDto[]>([]);
  let categories = $state<CategoryDto[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let editingId = $state<string | null>(null);
  let categoryId = $state('');
  let limit = $state('');
  let startMonth = $state(todayIso().slice(0, 7));
  let rollover = $state(false);
  let formError = $state<string | null>(null);

  const expenseCategories = $derived(categories.filter((category) => category.kind === 'expense'));
  const overCount = $derived(budgets.filter((budget) => budget.overBudget).length);

  async function load() {
    loading = true;
    error = null;
    try {
      [budgets, categories] = await Promise.all([listBudgets(month), listCategories()]);
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  async function changeMonth() {
    if (!month) month = todayIso().slice(0, 7);
    resetForm();
    notice = null;
    await load();
  }

  function resetForm() {
    editingId = null;
    categoryId = '';
    limit = '';
    startMonth = month;
    rollover = false;
    formError = null;
  }

  function startEdit(budget: BudgetProgressDto) {
    editingId = budget.budgetId;
    categoryId = budget.categoryId ?? '';
    limit = String(budget.limitMinor);
    startMonth = budget.startDate.slice(0, 7) || month;
    rollover = budget.rollover;
    formError = null;
    notice = null;
    document.getElementById('budget-form')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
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
    if (!limit.trim()) {
      formError = 'Nhập hạn mức ngân sách (VND).';
      return;
    }
    if (!startMonth) {
      formError = 'Chọn tháng bắt đầu áp dụng.';
      return;
    }
    busy = true;
    try {
      await saveBudget({
        id: editingId ?? undefined,
        categoryId: categoryId || undefined,
        limit: limit.trim(),
        startDate: `${startMonth}-01`,
        rollover: editingId ? undefined : rollover
      });
      notice = editingId
        ? 'Đã cập nhật ngân sách.'
        : 'Đã tạo ngân sách tháng. Ngân sách áp dụng từ tháng bắt đầu trở đi.';
      resetForm();
      await load();
    } catch (err) {
      formError = message(err);
    } finally {
      busy = false;
    }
  }

  async function remove(budget: BudgetProgressDto) {
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    if (!window.confirm(`Xoá ngân sách “${budget.categoryName}”?`)) return;
    busy = true;
    error = null;
    notice = null;
    try {
      await deleteBudget(budget.budgetId);
      if (editingId === budget.budgetId) resetForm();
      notice = 'Đã xoá ngân sách.';
      await load();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  function barWidth(percent: number): string {
    return `${Math.min(100, Math.max(0, percent))}%`;
  }

  onMount(load);
</script>

{#if notice}<div class="banner success">{notice}</div>{/if}
{#if error}<div class="banner error">{error}</div>{/if}

<section class="panel" id="budget-form">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>{editingId ? 'Sửa ngân sách' : 'Đặt ngân sách tháng'}</h2>
      <div class="sub">
        Ngân sách tháng theo danh mục chi (hoặc để trống danh mục = tổng chi tiêu). Ngân sách
        gắn danh mục cha tự cộng các danh mục con; dự báo cộng thêm các giao dịch định kỳ còn
        lại trong tháng. Chỉ tính giao dịch đã duyệt, không tính chuyển khoản nội bộ.
      </div>
    </div>
    <div class="field" style="min-width:150px">
      <label for="budget-month">Tháng xem</label>
      <input id="budget-month" type="month" bind:value={month} onchange={changeMonth} />
    </div>
  </div>

  <form onsubmit={submit}>
    <div class="form-grid">
      <div class="field">
        <label for="budget-category">Danh mục</label>
        <select id="budget-category" bind:value={categoryId} disabled={busy}>
          <option value="">Tổng chi tiêu (mọi danh mục)</option>
          {#each expenseCategories as category (category.id)}
            <option value={category.id}>
              {category.parentId ? '↳ ' : ''}{category.name}
              {category.scope === 'personal'
                ? ' · cá nhân'
                : category.scope === 'business'
                  ? ' · doanh nghiệp'
                  : ''}
            </option>
          {/each}
        </select>
      </div>
      <div class="field">
        <label for="budget-limit">Hạn mức tháng (VND)</label>
        <input id="budget-limit" bind:value={limit} placeholder="VD: 6000000" disabled={busy} />
      </div>
      <div class="field">
        <label for="budget-start">Bắt đầu từ tháng</label>
        <input id="budget-start" type="month" bind:value={startMonth} disabled={busy} />
      </div>
      {#if !editingId}
        <div class="field checkbox">
          <input id="budget-rollover" type="checkbox" bind:checked={rollover} disabled={busy} />
          <label for="budget-rollover">Ghi nhận số dư chuyển tiếp (lưu cấu hình)</label>
        </div>
      {/if}
    </div>
    {#if editingId}
      <div class="sub" style="margin:10px 0 0">
        Đang sửa ngân sách đã chọn. Cờ chuyển tiếp giữ nguyên khi cập nhật.
      </div>
    {/if}
    {#if formError}<div class="error-text">{formError}</div>{/if}
    <div class="actions">
      <button class="btn" type="submit" disabled={busy}>
        {busy ? 'Đang lưu…' : editingId ? 'Lưu thay đổi' : 'Tạo ngân sách'}
      </button>
      {#if editingId}
        <button class="btn secondary" type="button" onclick={resetForm} disabled={busy}>
          Huỷ sửa
        </button>
      {/if}
    </div>
  </form>
</section>

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Tiến độ ngân sách tháng {month}</h2>
      <div class="sub">
        Đã chi, còn lại, dự báo định kỳ và mức dự kiến cuối tháng cho từng ngân sách đang áp dụng.
      </div>
    </div>
    <div class="row-flex" style="flex:none">
      <span class="badge confirmed">{budgets.length} ngân sách</span>
      {#if overCount > 0}
        <span class="badge flag">{overCount} vượt hạn mức</span>
      {/if}
    </div>
  </div>

  {#if loading}
    <div class="empty">Đang tải ngân sách…</div>
  {:else if budgets.length === 0}
    <div class="empty">
      Chưa có ngân sách nào áp dụng cho tháng {month}. Tạo ngân sách ở khung phía trên.
    </div>
  {:else}
    <div class="budget-list">
      {#each budgets as budget (budget.budgetId)}
        <article class="budget-card" class:over={budget.overBudget}>
          <div class="budget-head">
            <div>
              <h3>
                {budget.categoryName}
                {#if budget.overBudget}
                  <span class="badge flag">Vượt hạn mức</span>
                {:else}
                  <span class="badge confirmed">{budget.percent}%</span>
                {/if}
              </h3>
              <div class="sub" style="margin:2px 0 0">
                Áp dụng từ {budget.startDate.slice(8)}/{budget.startDate.slice(5, 7)}/{budget.startDate.slice(0, 4)}
                {#if budget.rollover} · có số dư chuyển tiếp{/if}
              </div>
            </div>
            <div class="row-flex" style="flex:none">
              <button class="btn secondary small" onclick={() => startEdit(budget)} disabled={busy}>
                Sửa
              </button>
              <button class="btn danger small" onclick={() => remove(budget)} disabled={busy}>
                Xoá
              </button>
            </div>
          </div>

          <div
            class="budget-bar"
            role="progressbar"
            aria-label={`Tiến độ ${budget.categoryName}`}
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow={Math.min(100, budget.percent)}
          >
            <span
              class:over={budget.overBudget}
              style={`width: ${barWidth(budget.percent)}`}
            ></span>
          </div>

          <div class="budget-numbers">
            <div>
              <span class="muted">Đã chi</span>
              <strong class:neg={budget.overBudget}>
                {formatMoney(budget.spentMinor, 'VND')}
              </strong>
            </div>
            <div>
              <span class="muted">Hạn mức</span>
              <strong>{formatMoney(budget.limitMinor, 'VND')}</strong>
            </div>
            <div>
              <span class="muted">{budget.remainingMinor >= 0 ? 'Còn lại' : 'Vượt'}</span>
              <strong class:neg={budget.remainingMinor < 0}>
                {formatMoney(Math.abs(budget.remainingMinor), 'VND')}
              </strong>
            </div>
            <div>
              <span class="muted">Dự báo định kỳ còn lại</span>
              <strong>{formatMoney(budget.recurringForecastMinor, 'VND')}</strong>
            </div>
            <div>
              <span class="muted">Dự kiến cuối tháng</span>
              <strong class:neg={budget.projectedMinor > budget.limitMinor}>
                {formatMoney(budget.projectedMinor, 'VND')}
              </strong>
            </div>
          </div>

          {#if budget.byCategory.length > 0}
            <div class="budget-breakdown">
              <span class="muted">Chi tiết theo danh mục:</span>
              {#each budget.byCategory as item (item.categoryId ?? item.name)}
                <span class="breakdown-item">
                  {item.name}
                  <strong>{formatMoney(item.spentMinor, 'VND')}</strong>
                  <span class="muted">({item.transactionCount} GD)</span>
                </span>
              {/each}
            </div>
          {/if}
        </article>
      {/each}
    </div>
  {/if}
</section>

<style>
  .budget-list {
    display: grid;
    gap: 12px;
  }
  .budget-card {
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--panel-2);
    padding: 14px;
  }
  .budget-card.over {
    border-color: color-mix(in srgb, var(--danger) 35%, transparent);
  }
  .budget-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin-bottom: 10px;
  }
  .budget-head h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 650;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .budget-bar {
    height: 10px;
    border-radius: 999px;
    overflow: hidden;
    background: var(--selection);
    margin-bottom: 12px;
  }
  .budget-bar span {
    display: block;
    height: 100%;
    border-radius: 999px;
    background: var(--brand);
    transition: width 0.2s ease;
  }
  .budget-bar span.over {
    background: var(--danger);
  }
  .budget-numbers {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    gap: 8px 14px;
  }
  .budget-numbers > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
  }
  .budget-numbers strong {
    font-size: 13.5px;
    font-weight: 600;
  }
  .budget-breakdown {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 10px;
    align-items: center;
    margin-top: 12px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .breakdown-item {
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--panel);
    border: 1px solid var(--line);
  }
  .breakdown-item strong {
    font-weight: 600;
  }
</style>
