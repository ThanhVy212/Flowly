<script lang="ts">
  import { onMount } from 'svelte';
  import { addTransaction, isTauri, listAccounts, listCategories } from '$lib/backend';
  import { formatMoney, todayIso } from '$lib/format';
  import { message } from '$lib/state.svelte';
  import type { AccountDto, CategoryDto } from '$lib/types';

  let accounts = $state<AccountDto[]>([]);
  let categories = $state<CategoryDto[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let saving = $state(false);

  let accountId = $state('');
  let amount = $state('');
  let date = $state(todayIso());
  let note = $state('');
  let categoryId = $state('');
  let status = $state<'pending' | 'confirmed'>('pending');

  async function load() {
    loading = true;
    try {
      [accounts, categories] = await Promise.all([listAccounts(), listCategories()]);
      if (!accountId && accounts.length > 0) accountId = accounts[0].id;
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    if (!accountId) {
      error = 'Chọn tài khoản.';
      return;
    }
    if (!amount.trim()) {
      error = 'Nhập số tiền (ví dụ -45.000 hoặc 1.500.000).';
      return;
    }
    saving = true;
    try {
      const txn = await addTransaction({
        accountId,
        amount: amount.trim(),
        date,
        note: note.trim() || undefined,
        categoryId: categoryId || undefined,
        confirm: status === 'confirmed'
      });
      notice = `Đã lưu ${formatMoney(txn.amountMinor, txn.currency)} — ${
        txn.status === 'pending' ? 'chờ duyệt' : 'đã duyệt'
      }.`;
      amount = '';
      note = '';
      categoryId = '';
    } catch (err) {
      error = message(err);
    } finally {
      saving = false;
    }
  }

  onMount(load);
</script>

<section class="panel" style="max-width:760px">
  <h2>Nhập giao dịch</h2>
  <div class="sub">
    Số âm là chi, số dương là thu. Hỗ trợ định dạng Việt Nam: 1.500.000, -45.000.
  </div>

  {#if loading}
    <div class="empty">Đang tải tài khoản…</div>
  {:else if accounts.length === 0}
    <div class="empty">
      Chưa có tài khoản. <a href="/">Tạo tài khoản trước</a> rồi quay lại.
    </div>
  {:else}
    <form onsubmit={submit}>
      <div class="form-grid">
        <div class="field">
          <label for="account">Tài khoản</label>
          <select id="account" bind:value={accountId}>
            {#each accounts as account (account.id)}
              <option value={account.id}>{account.name} ({account.currency})</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="amount">Số tiền</label>
          <input
            id="amount"
            bind:value={amount}
            inputmode="decimal"
            placeholder="-45.000"
            autocomplete="off"
          />
        </div>
        <div class="field">
          <label for="date">Ngày</label>
          <input id="date" type="date" bind:value={date} />
        </div>
        <div class="field">
          <label for="category">Danh mục (tuỳ chọn)</label>
          <select id="category" bind:value={categoryId}>
            <option value="">— Chưa phân loại —</option>
            {#each categories as category (category.id)}
              <option value={category.id}>{category.name}</option>
            {/each}
          </select>
        </div>
        <div class="field" style="grid-column:1 / -1">
          <label for="note">Nội dung</label>
          <input id="note" bind:value={note} placeholder="GRAB* RIDE" autocomplete="off" />
        </div>
        <div class="field">
          <label for="status">Trạng thái</label>
          <select id="status" bind:value={status}>
            <option value="pending">Chờ duyệt (không tính số dư)</option>
            <option value="confirmed">Đã duyệt</option>
          </select>
        </div>
      </div>

      <div class="actions">
        <button class="btn" type="submit" disabled={saving}>
          {saving ? 'Đang lưu…' : 'Lưu giao dịch'}
        </button>
        <a class="btn secondary" href="/pending">Xem chờ duyệt</a>
      </div>
    </form>
  {/if}

  {#if error}<div class="error-text">{error}</div>{/if}
  {#if notice}<div class="success-text">{notice}</div>{/if}
</section>
