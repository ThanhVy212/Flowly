<script lang="ts">
  import { onMount } from 'svelte';
  import {
    confirmTransactions,
    deleteTransaction,
    isTauri,
    listCategories,
    listPending,
    listUnclassified,
    setTransactionCategory,
    setTransactionScope
  } from '$lib/backend';
  import TxnDetails from '$lib/TxnDetails.svelte';
  import { formatDate, formatDualSigned } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type { CategoryDto, TxnDto } from '$lib/types';

  /** Load the full pending/unclassified lists instead of capping at 500. */
  const LIST_LIMIT = 100_000;

  let pending = $state<TxnDto[]>([]);
  let unclassified = $state<TxnDto[]>([]);
  let categories = $state<CategoryDto[]>([]);
  let selected = $state<string[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  async function load() {
    loading = true;
    error = null;
    try {
      [pending, unclassified, categories] = await Promise.all([
        listPending(LIST_LIMIT),
        listUnclassified(LIST_LIMIT),
        listCategories()
      ]);
      selected = selected.filter((id) => pending.some((txn) => txn.id === id));
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  async function confirmIds(ids: string[]) {
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    if (ids.length === 0) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const count = await confirmTransactions(ids);
      notice = `Đã duyệt ${count} giao dịch. Số dư đã cập nhật.`;
      selected = [];
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function remove(id: string) {
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      await deleteTransaction(id);
      notice = 'Đã xoá mềm giao dịch (vẫn còn trong backup).';
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function assignCategory(id: string, categoryId: string) {
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    if (!categoryId) return;
    busy = true;
    error = null;
    notice = null;
    try {
      await setTransactionCategory(id, categoryId);
      notice = 'Đã gán danh mục.';
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function assignScope(id: string, scope: 'personal' | 'business' | '') {
    if (!isTauri) {
      error = 'Chế độ xem trước: thao tác ghi cần app Tauri.';
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      await setTransactionScope(id, scope);
      notice =
        scope === 'business'
          ? 'Đã chuyển sang chi phí doanh nghiệp.'
          : scope === 'personal'
            ? 'Đã chuyển sang chi tiêu cá nhân.'
            : 'Đã bỏ phân loại.';
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  onMount(load);
</script>

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Duyệt &amp; phân loại giao dịch</h2>
      <div class="sub">
        Giao dịch chờ duyệt không ảnh hưởng số dư. Kiểm tra rồi duyệt để tính vào báo cáo.
        Khoản chi đã duyệt mà chưa gán loại hoặc danh mục nằm ở mục bên dưới.
      </div>
    </div>
    <div class="row-flex">
      <button
        class="btn secondary small"
        onclick={() => (selected = pending.map((txn) => txn.id))}
        disabled={pending.length === 0 || busy}>Chọn tất cả</button
      >
      <button
        class="btn small"
        onclick={() => confirmIds(selected)}
        disabled={selected.length === 0 || busy}
      >
        Duyệt đã chọn ({selected.length})
      </button>
    </div>
  </div>

  {#if error}<div class="banner error" style="margin-top:12px">{error}</div>{/if}
  {#if notice}<div class="banner success" style="margin-top:12px">{notice}</div>{/if}

  {#if loading}
    <div class="empty">Đang tải…</div>
  {:else if pending.length === 0}
    <div class="empty">Không có giao dịch chờ duyệt. 🎉</div>
  {:else}
    <table>
      <thead>
        <tr>
          <th style="width:34px"></th>
          <th>Ngày</th>
          <th>Nội dung</th>
          <th>Tài khoản</th>
          <th class="num">Số tiền</th>
          <th>Loại</th>
          <th>Danh mục</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each pending as txn (txn.id)}
          <tr>
            <td><input type="checkbox" value={txn.id} bind:group={selected} /></td>
            <td class="muted nowrap">{formatDate(txn.occurredDate)}</td>
            <td>
              {txn.note || '(không ghi chú)'}
              {#if txn.flag}<span class="badge flag" style="margin-left:6px">{txn.flag}</span>{/if}
              {#if txn.scope === 'business' && (txn.businessParty || txn.invoiceNumber)}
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
            <td class="num" class:neg={txn.amountMinor < 0} class:pos={txn.amountMinor > 0}>
              {formatDualSigned(txn.amountMinor, txn.currency, txn.baseAmountMinor)}
            </td>
            <td>
              <select
                value={txn.scope ?? ''}
                onchange={(event) => {
                  const target = event.currentTarget as HTMLSelectElement;
                  const nextScope = target.value as '' | 'personal' | 'business';
                  target.value = txn.scope ?? '';
                  void assignScope(txn.id, nextScope);
                }}
                disabled={busy}
              >
                <option value="">Chưa loại</option>
                <option value="personal">Cá nhân</option>
                <option value="business">Doanh nghiệp</option>
              </select>
            </td>
            <td>
              <select
                value=""
                onchange={(event) => {
                  const target = event.currentTarget as HTMLSelectElement;
                  const selectedCategory = target.value;
                  target.value = '';
                  if (selectedCategory) void assignCategory(txn.id, selectedCategory);
                }}
                disabled={busy}
              >
                <option value="">{txn.category ?? 'Gán…'}</option>
                {#each categories.filter((category) => category.name !== txn.category) as category (category.id)}
                  <option value={category.id}>{category.name}</option>
                {/each}
              </select>
            </td>
            <td>
              <div class="row-flex" style="flex-wrap:nowrap;gap:6px">
                <button class="btn small" onclick={() => confirmIds([txn.id])} disabled={busy}>
                  Duyệt
                </button>
                <a class="btn small secondary" href={`/transactions?edit=${txn.id}`}>Sửa</a>
                <button class="btn small danger" onclick={() => remove(txn.id)} disabled={busy}>
                  Xoá
                </button>
              </div>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</section>

<section class="panel" id="unclassified">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Đã duyệt nhưng chưa phân loại</h2>
      <div class="sub">
        Khoản chi đã duyệt chưa gán Cá nhân/Doanh nghiệp (đang cộng vào “Chưa phân loại” trong
        báo cáo) hoặc chưa có danh mục. Gán đủ cả hai để rời danh sách này.
      </div>
    </div>
    <span class="badge pending">{unclassified.length} khoản</span>
  </div>

  {#if loading}
    <div class="empty">Đang tải…</div>
  {:else if unclassified.length === 0}
    <div class="empty">Không còn khoản chi đã duyệt nào chưa phân loại. 🎉</div>
  {:else}
    <table>
      <thead>
        <tr>
          <th>Ngày</th>
          <th>Nội dung</th>
          <th>Tài khoản</th>
          <th class="num">Số tiền</th>
          <th>Loại</th>
          <th>Danh mục</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each unclassified as txn (txn.id)}
          <tr>
            <td class="muted nowrap">{formatDate(txn.occurredDate)}</td>
            <td>
              {txn.note || '(không ghi chú)'}
              {#if txn.scope === 'business' && (txn.businessParty || txn.invoiceNumber)}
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
            <td class="num" class:neg={txn.amountMinor < 0} class:pos={txn.amountMinor > 0}>
              {formatDualSigned(txn.amountMinor, txn.currency, txn.baseAmountMinor)}
            </td>
            <td>
              <select
                value={txn.scope ?? ''}
                onchange={(event) => {
                  const target = event.currentTarget as HTMLSelectElement;
                  const nextScope = target.value as '' | 'personal' | 'business';
                  target.value = txn.scope ?? '';
                  void assignScope(txn.id, nextScope);
                }}
                disabled={busy}
              >
                <option value="">Chưa loại</option>
                <option value="personal">Cá nhân</option>
                <option value="business">Doanh nghiệp</option>
              </select>
            </td>
            <td>
              <select
                value=""
                onchange={(event) => {
                  const target = event.currentTarget as HTMLSelectElement;
                  const selectedCategory = target.value;
                  target.value = '';
                  if (selectedCategory) void assignCategory(txn.id, selectedCategory);
                }}
                disabled={busy}
              >
                <option value="">{txn.category ?? 'Gán…'}</option>
                {#each categories.filter((category) => category.name !== txn.category) as category (category.id)}
                  <option value={category.id}>{category.name}</option>
                {/each}
              </select>
            </td>
            <td>
              <div class="row-flex" style="flex-wrap:nowrap;gap:6px">
                <a class="btn small secondary" href={`/transactions?edit=${txn.id}`}>Sửa</a>
                <button class="btn small danger" onclick={() => remove(txn.id)} disabled={busy}>
                  Xoá
                </button>
              </div>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</section>
