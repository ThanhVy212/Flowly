<script lang="ts">
  import { onMount } from 'svelte';
  import {
    createTransfer,
    isTauri,
    listAccounts,
    searchTransactions,
    unlinkTransfer
  } from '$lib/backend';
  import DateField from '$lib/DateField.svelte';
  import { accountTypeLabel, formatDate, formatDualSigned, todayIso } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type { AccountDto, TxnDto } from '$lib/types';

  /** Load all recent transactions (no hidden 200-row cap). */
  const RECENT_LIMIT = 100_000;

  let accounts = $state<AccountDto[]>([]);
  let recent = $state<TxnDto[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let fromAccountId = $state('');
  let toAccountId = $state('');
  let amount = $state('');
  let toAmount = $state('');
  let date = $state(todayIso());
  let note = $state('');

  const liveAccounts = $derived(accounts.filter((account) => !account.archived));
  const fromAccount = $derived(accounts.find((account) => account.id === fromAccountId));
  const toAccount = $derived(accounts.find((account) => account.id === toAccountId));
  const crossCurrency = $derived(
    Boolean(fromAccount && toAccount && fromAccount.currency !== toAccount.currency)
  );
  const bothForeign = $derived(
    crossCurrency && fromAccount?.currency !== 'VND' && toAccount?.currency !== 'VND'
  );

  const transferGroups = $derived.by(() => {
    const groups = new Map<string, TxnDto[]>();
    for (const txn of recent) {
      if (!txn.transferGroupId) continue;
      const list = groups.get(txn.transferGroupId) ?? [];
      list.push(txn);
      groups.set(txn.transferGroupId, list);
    }
    return [...groups.entries()].map(([id, legs]) => ({
      id,
      legs,
      outLeg: legs.find((leg) => leg.amountMinor < 0) ?? legs[0],
      inLeg: legs.find((leg) => leg.amountMinor > 0) ?? legs[legs.length - 1]
    }));
  });

  async function load() {
    loading = true;
    error = null;
    try {
      const [nextAccounts, page] = await Promise.all([
        listAccounts(),
        searchTransactions({ limit: RECENT_LIMIT })
      ]);
      accounts = nextAccounts;
      recent = page.rows;
      if (!fromAccountId || !accounts.some((account) => account.id === fromAccountId)) {
        fromAccountId = liveAccounts[0]?.id ?? '';
      }
      if (!toAccountId || !accounts.some((account) => account.id === toAccountId)) {
        toAccountId = liveAccounts.find((account) => account.id !== fromAccountId)?.id ?? '';
      }
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  async function reloadRecent() {
    try {
      const page = await searchTransactions({ limit: RECENT_LIMIT });
      recent = page.rows;
    } catch (err) {
      error = message(err);
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: tạo chuyển khoản cần app Tauri.';
      return;
    }
    if (!fromAccountId || !toAccountId) {
      error = 'Chọn tài khoản nguồn và tài khoản đích.';
      return;
    }
    if (fromAccountId === toAccountId) {
      error = 'Tài khoản nguồn và đích phải khác nhau.';
      return;
    }
    if (!amount.trim()) {
      error = 'Nhập số tiền chuyển (dương).';
      return;
    }
    if (crossCurrency && !toAmount.trim()) {
      error = `Nhập số tiền thực nhận trên tài khoản đích (${toAccount?.currency}).`;
      return;
    }
    if (bothForeign) {
      error = 'Chỉ hỗ trợ chuyển VND ↔ ngoại tệ; cần một tài khoản VND.';
      return;
    }
    if (!date) {
      error = 'Chọn ngày chuyển khoản.';
      return;
    }
    busy = true;
    try {
      await createTransfer({
        fromAccountId,
        toAccountId,
        amount: amount.trim(),
        toAmount: crossCurrency ? toAmount.trim() : undefined,
        date,
        note: note.trim() || undefined
      });
      notice = 'Đã tạo chuyển khoản nội bộ (2 chân đã duyệt, không tính vào thu/chi).';
      amount = '';
      toAmount = '';
      note = '';
      await reloadRecent();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function unlink(groupId: string, legs: TxnDto[]) {
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    const leg = legs[0];
    if (!leg) return;
    if (
      !window.confirm(
        'Hủy liên kết chuyển khoản? Hai chân sẽ trở thành giao dịch thường để bạn sửa/xoá riêng.'
      )
    ) {
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      const count = await unlinkTransfer(leg.id);
      notice = `Đã hủy liên kết ${count} chân chuyển khoản (nhóm ${groupId.slice(0, 8)}…).`;
      await reloadRecent();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  onMount(load);
</script>

{#if error}<div class="banner error">{error}</div>{/if}
{#if notice}<div class="banner success">{notice}</div>{/if}

<section class="panel">
  <h2>Chuyển khoản nội bộ</h2>
  <div class="sub">
    Chuyển tiền giữa hai tài khoản của bạn (cùng loại tiền, hoặc VND ↔ ngoại tệ). Flowly tạo
    hai chân đã duyệt và liên kết chúng để số dư đúng nhưng báo cáo thu/chi không bị đội lên.
  </div>

  {#if loading}
    <div class="empty">Đang tải tài khoản…</div>
  {:else if liveAccounts.length < 2}
    <div class="empty">
      Cần ít nhất 2 tài khoản đang dùng để chuyển khoản. <a href="/manage">Quản lý tài khoản →</a>
    </div>
  {:else}
    <form onsubmit={submit}>
      <div class="form-grid">
        <div class="field">
          <label for="tr-from">Từ tài khoản (tiền ra)</label>
          <select id="tr-from" bind:value={fromAccountId} disabled={busy}>
            {#each liveAccounts as account (account.id)}
              <option value={account.id}>
                {account.name} · {account.currency}
              </option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="tr-to">Đến tài khoản (tiền vào)</label>
          <select id="tr-to" bind:value={toAccountId} disabled={busy}>
            {#each liveAccounts as account (account.id)}
              <option value={account.id}>
                {account.name} · {account.currency}
              </option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="tr-amount">
            Số tiền chuyển ({fromAccount?.currency ?? 'VND'})
          </label>
          <input id="tr-amount" bind:value={amount} placeholder="VD: 500000" disabled={busy} />
        </div>
        {#if crossCurrency}
          <div class="field">
            <label for="tr-to-amount">Số tiền nhận được ({toAccount?.currency})</label>
            <input
              id="tr-to-amount"
              bind:value={toAmount}
              placeholder="VD: 20"
              disabled={busy}
            />
          </div>
        {/if}
        <div class="field">
          <label for="tr-date">Ngày</label>
          <DateField id="tr-date" bind:value={date} />
        </div>
        <div class="field" style="grid-column:span 2">
          <label for="tr-note">Ghi chú</label>
          <input id="tr-note" bind:value={note} placeholder="VD: Nạp tiền vào ví MoMo" disabled={busy} />
        </div>
      </div>
      {#if fromAccount && toAccount}
        <div class="sub" style="margin:12px 0 0">
          {fromAccount.name} ({accountTypeLabel(fromAccount.accountType)}, {fromAccount.currency})
          → {toAccount.name} ({accountTypeLabel(toAccount.accountType)}, {toAccount.currency}).
          {#if fromAccountId === toAccountId}
            <span class="neg">Chọn hai tài khoản khác nhau.</span>
          {:else if bothForeign}
            <span class="neg">Chưa hỗ trợ đổi trực tiếp hai loại ngoại tệ khác nhau.</span>
          {:else if crossCurrency}
            Hệ thống tự tính tỷ giá từ số tiền chuyển và số tiền nhận.
          {:else}
            Hai chân cùng số tiền.
          {/if}
        </div>
      {/if}
      <div class="actions">
        <button
          class="btn"
          type="submit"
          disabled={busy || fromAccountId === toAccountId || bothForeign}
        >
          {busy ? 'Đang lưu…' : 'Tạo chuyển khoản'}
        </button>
        <span class="muted" style="font-size:12px">
          Cả hai chân được ghi nhận là đã duyệt ngay.
        </span>
      </div>
    </form>
  {/if}
</section>

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Chuyển khoản gần đây</h2>
      <div class="sub">
        Hủy liên kết nếu muốn sửa/xoá riêng từng chân hoặc đã nhập nhầm.
      </div>
    </div>
    <span class="badge confirmed">{transferGroups.length} nhóm</span>
  </div>

  {#if loading}
    <div class="empty">Đang tải…</div>
  {:else if transferGroups.length === 0}
    <div class="empty">Chưa có chuyển khoản nội bộ nào.</div>
  {:else}
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th>Ngày</th>
            <th>Luồng tiền</th>
            <th>Ghi chú</th>
            <th class="num">Tiền ra</th>
            <th class="num">Tiền vào</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each transferGroups as group (group.id)}
            <tr>
              <td class="muted nowrap">{formatDate(group.outLeg.occurredDate)}</td>
              <td>
                <strong>{group.outLeg.accountName}</strong>
                <span class="muted"> → </span>
                <strong>{group.inLeg.accountName}</strong>
              </td>
              <td>{group.outLeg.note || '—'}</td>
              <td class="num neg">
                {formatDualSigned(
                  group.outLeg.amountMinor,
                  group.outLeg.currency,
                  group.outLeg.baseAmountMinor
                )}
              </td>
              <td class="num pos">
                {formatDualSigned(
                  group.inLeg.amountMinor,
                  group.inLeg.currency,
                  group.inLeg.baseAmountMinor
                )}
              </td>
              <td>
                <button
                  class="btn secondary small"
                  onclick={() => unlink(group.id, group.legs)}
                  disabled={busy}
                >
                  Hủy liên kết
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>

<style>
  .table-scroll {
    overflow-x: auto;
  }
  .table-scroll table {
    min-width: 760px;
  }
</style>
