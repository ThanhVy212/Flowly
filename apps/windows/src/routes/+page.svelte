<script lang="ts">
  import { onMount } from 'svelte';
  import {
    addAccount,
    addCheckpoint,
    getSummary,
    isTauri,
    listCheckpoints,
    listTransactions,
    monthRange
  } from '$lib/backend';
  import DateField from '$lib/DateField.svelte';
  import TxnDetails from '$lib/TxnDetails.svelte';
  import {
    accountTypeLabel,
    formatDate,
    formatDualSigned,
    formatMoney,
    formatSigned,
    todayIso
  } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type { CheckpointDriftDto, SummaryDto, TxnDto } from '$lib/types';

  let summary = $state<SummaryDto | null>(null);
  let recent = $state<TxnDto[]>([]);
  let checkpoints = $state<CheckpointDriftDto[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let showAccountForm = $state(false);
  let accountName = $state('');
  let accountType = $state('bank');
  let accountCurrency = $state('VND');
  let opening = $state('0');
  let last4 = $state('');
  let savingAccount = $state(false);

  let cpAccountId = $state('');
  let cpDate = $state(todayIso());
  let cpBalance = $state('');
  let savingCheckpoint = $state(false);
  const driftRows = $derived(checkpoints.filter((row) => row.deltaMinor !== 0));
  const cpCurrency = $derived(
    summary?.accounts.find((account) => account.id === cpAccountId)?.currency ?? 'VND'
  );

  async function load() {
    loading = true;
    error = null;
    summary = null;
    recent = [];
    checkpoints = [];
    try {
      const range = monthRange();
      [summary, recent, checkpoints] = await Promise.all([
        getSummary(range.from, range.to),
        listTransactions(12),
        listCheckpoints()
      ]);
      if (!summary.accounts.some((account) => account.id === cpAccountId)) {
        cpAccountId = summary.accounts[0]?.id ?? '';
      }
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  async function submitAccount() {
    error = null;
    notice = null;
    if (!accountName.trim()) {
      error = 'Nhập tên tài khoản.';
      return;
    }
    savingAccount = true;
    try {
      await addAccount({
        name: accountName.trim(),
        accountType,
        currency: accountCurrency,
        openingBalance: opening,
        last4: last4.trim() || undefined
      });
      notice = `Đã tạo tài khoản ${accountName.trim()}.`;
      accountName = '';
      opening = '0';
      last4 = '';
      showAccountForm = false;
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      savingAccount = false;
    }
  }

  async function submitCheckpoint() {
    error = null;
    notice = null;
    if (!cpAccountId) {
      error = 'Chọn tài khoản cần đối soát.';
      return;
    }
    if (!cpBalance.trim()) {
      error = 'Nhập số dư thực tế trên sao kê.';
      return;
    }
    savingCheckpoint = true;
    try {
      const account = summary?.accounts.find((item) => item.id === cpAccountId);
      await addCheckpoint({
        accountId: cpAccountId,
        balance: cpBalance,
        date: cpDate
      });
      notice = `Đã ghi số dư đối soát${account ? ` cho ${account.name}` : ''} ngày ${formatDate(cpDate)}.`;
      cpBalance = '';
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      savingCheckpoint = false;
    }
  }

  function share(part: number): string {
    if (!summary) return '0%';
    const total =
      summary.split.personalExpenseMinor +
      summary.split.businessExpenseMinor +
      summary.split.unclassifiedExpenseMinor;
    return total > 0 ? `${Math.max(0, (part / total) * 100).toFixed(1)}%` : '0%';
  }

  onMount(load);
</script>

{#if notice}
  <div class="banner success">{notice}</div>
{/if}
{#if error}
  <div class="banner error">{error}</div>
{/if}

<div class="cards">
  <div class="card">
    <div class="label">Tổng số dư</div>
    {#if summary && summary.totals.length > 0}
      {#each summary.totals as total (total.currency)}
        <div class="value">{formatMoney(total.balanceMinor, total.currency)}</div>
      {/each}
    {:else}
      <div class="value">—</div>
    {/if}
    <div class="hint">Chỉ tính giao dịch đã duyệt</div>
  </div>
  <div class="card">
    <div class="label">Thu tháng này</div>
    <div class="value pos">
      {summary ? formatMoney(summary.cashflow.incomeMinor, summary.cashflow.currency) : '—'}
    </div>
    <div class="hint">{summary?.cashflow.transactionCount ?? 0} giao dịch thu + chi</div>
  </div>
  <div class="card">
    <div class="label">Chi tháng này</div>
    <div class="value neg">
      {summary ? formatMoney(summary.cashflow.expenseMinor, summary.cashflow.currency) : '—'}
    </div>
    <div class="hint">Không tính chuyển khoản nội bộ</div>
  </div>
  <div class="card">
    <div class="label">Chờ duyệt</div>
    <div class="value">{summary?.pendingCount ?? 0}</div>
    <div class="hint"><a href="/pending">Duyệt ngay →</a></div>
  </div>
</div>

{#if summary}
  <section class="panel">
    <div class="row-flex" style="justify-content:space-between;margin-bottom:2px">
      <div>
        <h2 style="margin-bottom:2px">Cá nhân &amp; doanh nghiệp</h2>
        <div class="sub" style="margin-bottom:0">
          Chi tiêu tháng này, tách phần gửi kế toán. Chỉ tính giao dịch đã duyệt.
        </div>
      </div>
      <a class="btn secondary small" href="/report">Báo cáo chi tiết →</a>
    </div>

    <div class="split-bar" style="margin-top:14px">
      <span class="personal" style="width:{share(summary.split.personalExpenseMinor)}"></span>
      <span class="business" style="width:{share(summary.split.businessExpenseMinor)}"></span>
      <span class="unclassified" style="width:{share(summary.split.unclassifiedExpenseMinor)}"></span>
    </div>
    <div class="legend" style="margin-bottom:14px">
      <span><i class="personal"></i>Cá nhân</span>
      <span><i class="business"></i>Doanh nghiệp</span>
      <span><i class="unclassified"></i>Chưa phân loại</span>
    </div>

    <div class="stat-row">
      <div class="stat">
        <div class="label">Chi cá nhân</div>
        <div class="value pos">
          {formatMoney(summary.split.personalExpenseMinor, summary.split.currency)}
        </div>
        <div class="note">So sánh với cùng kỳ ở trang Báo cáo</div>
      </div>
      <div class="stat">
        <div class="label">Chi doanh nghiệp</div>
        <div class="value" style="color:#0a84ff">
          {formatMoney(summary.split.businessExpenseMinor, summary.split.currency)}
        </div>
        <div class="note">Xuất CSV để gửi kế toán</div>
      </div>
      <div class="stat">
        <div class="label">Chưa phân loại</div>
        <div class="value">
          {formatMoney(summary.split.unclassifiedExpenseMinor, summary.split.currency)}
        </div>
        <div class="note">
          {#if summary.split.unclassifiedExpenseMinor > 0}
            <a href="/pending#unclassified">Phân loại ngay →</a>
          {:else}
            Đã phân loại hết
          {/if}
        </div>
      </div>
    </div>
  </section>
{/if}

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Tài khoản</h2>
      <div class="sub">Số dư = số dư đầu kỳ + giao dịch đã duyệt.</div>
    </div>
    <button class="btn secondary small" onclick={() => (showAccountForm = !showAccountForm)}>
      {showAccountForm ? 'Đóng' : '+ Thêm tài khoản'}
    </button>
  </div>

  {#if showAccountForm}
    <div class="form-grid" style="margin-bottom:16px">
      <div class="field">
        <label for="acc-name">Tên</label>
        <input id="acc-name" bind:value={accountName} placeholder="MB Bank" />
      </div>
      <div class="field">
        <label for="acc-type">Loại</label>
        <select id="acc-type" bind:value={accountType}>
          <option value="bank">Ngân hàng</option>
          <option value="ewallet">Ví điện tử</option>
          <option value="cash">Tiền mặt</option>
          <option value="credit_card">Thẻ tín dụng</option>
          <option value="savings">Tiết kiệm</option>
        </select>
      </div>
      <div class="field">
        <label for="acc-ccy">Tiền tệ</label>
        <select id="acc-ccy" bind:value={accountCurrency}>
          <option value="VND">VND</option>
          <option value="USD">USD</option>
          <option value="CNY">CNY</option>
        </select>
      </div>
      <div class="field">
        <label for="acc-open">Số dư đầu kỳ ({accountCurrency})</label>
        <input id="acc-open" bind:value={opening} inputmode="decimal" placeholder="1.500.000" />
      </div>
      <div class="field">
        <label for="acc-last4">4 số cuối (tuỳ chọn)</label>
        <input id="acc-last4" bind:value={last4} maxlength="4" placeholder="1234" />
      </div>
    </div>
    <button class="btn" onclick={submitAccount} disabled={savingAccount}>
      {savingAccount ? 'Đang lưu…' : 'Lưu tài khoản'}
    </button>
  {/if}

  {#if loading}
    <div class="empty">Đang tải…</div>
  {:else if !summary || summary.accounts.length === 0}
    <div class="empty">Chưa có tài khoản. Thêm tài khoản đầu tiên để bắt đầu.</div>
  {:else}
    <table>
      <thead>
        <tr>
          <th>Tài khoản</th>
          <th>Loại</th>
          <th class="num">Số dư</th>
          <th class="num">Chờ duyệt</th>
        </tr>
      </thead>
      <tbody>
        {#each summary.accounts as account (account.id)}
          <tr>
            <td><strong>{account.name}</strong></td>
            <td class="muted">{accountTypeLabel(account.accountType)}</td>
            <td class="num">{formatMoney(account.balanceMinor, account.currency)}</td>
            <td class="num">{account.pendingCount > 0 ? account.pendingCount : '—'}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</section>

<section class="panel">
  <h2>Đối soát số dư</h2>
  <div class="sub">
    Ghi số dư thực tế từ sao kê tại một ngày; app so với số dư tính từ sổ (chỉ tính giao dịch đã
    duyệt có ngày ≤ ngày đối soát). Lệch 0 = khớp; lệch khác 0 = thiếu/thừa giao dịch hoặc còn
    giao dịch chờ duyệt.
  </div>
  {#if loading}
    <div class="empty">Đang tải…</div>
  {:else if summary && summary.accounts.length > 0}
    <div class="form-grid" style="margin-top:12px">
      <div class="field">
        <label for="cp-acc">Tài khoản</label>
        <select id="cp-acc" bind:value={cpAccountId}>
          {#each summary.accounts as account (account.id)}
            <option value={account.id}>{account.name}</option>
          {/each}
        </select>
      </div>
      <div class="field">
        <label for="cp-date">Số dư tại cuối ngày</label>
        <DateField id="cp-date" bind:value={cpDate} />
      </div>
      <div class="field">
        <label for="cp-bal">Số dư thực tế (sao kê, {cpCurrency})</label>
        <input id="cp-bal" bind:value={cpBalance} inputmode="decimal" placeholder="10.800.000" />
      </div>
    </div>
    <div class="actions">
      <button class="btn" onclick={submitCheckpoint} disabled={savingCheckpoint}>
        {savingCheckpoint ? 'Đang ghi…' : 'Ghi số dư đối soát'}
      </button>
    </div>
  {/if}
  {#if !loading && checkpoints.length === 0}
    <div class="empty">Chưa có checkpoint. Ghi số dư cuối kỳ từ sao kê để bắt đầu đối soát.</div>
  {:else if checkpoints.length > 0}
    <table>
      <thead>
        <tr>
          <th>Tài khoản</th>
          <th>Ngày</th>
          <th class="num">Sao kê</th>
          <th class="num">Sổ app</th>
          <th class="num">Lệch</th>
          <th>Kết quả</th>
        </tr>
      </thead>
      <tbody>
        {#each checkpoints as row (row.accountId)}
          <tr>
            <td><strong>{row.name}</strong></td>
            <td class="muted nowrap">{formatDate(row.asOf)}</td>
            <td class="num">{formatMoney(row.checkpointMinor, row.currency)}</td>
            <td class="num">{formatMoney(row.computedMinor, row.currency)}</td>
            <td class="num" class:neg={row.deltaMinor < 0} class:pos={row.deltaMinor > 0}>
              {row.deltaMinor === 0
                ? formatMoney(0, row.currency)
                : formatSigned(row.deltaMinor, row.currency)}
            </td>
            <td>
              {#if row.deltaMinor === 0}
                <span class="badge confirmed">Khớp</span>
              {:else}
                <span class="badge flag">Lệch — kiểm tra</span>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>

    {#each driftRows as row (row.accountId)}
      {@const afterPending = row.deltaMinor + row.pendingSumMinor}
      <div class="drift-detail">
        <div class="drift-head">
          <strong>{row.name}</strong>
          <span class="badge flag">Lệch {formatSigned(row.deltaMinor, row.currency)}</span>
          <span class="muted">đối soát đến hết {formatDate(row.asOf)}</span>
        </div>

        {#if row.pendingRows.length > 0}
          <div class="drift-hint">
            Có {row.pendingRows.length} giao dịch chờ duyệt đến ngày này, tổng {formatSigned(
              row.pendingSumMinor,
              row.currency
            )}.
            {#if afterPending === 0}
              <strong>Nếu duyệt hết sẽ khớp.</strong>
              <a href="/pending">Duyệt ngay →</a>
            {:else}
              Nếu duyệt hết, lệch còn {formatSigned(afterPending, row.currency)} — vẫn cần kiểm tra thêm.
            {/if}
          </div>
          <table class="drift-table">
            <thead>
              <tr>
                <th>Ngày</th>
                <th>Nội dung</th>
                <th class="num">Số tiền</th>
              </tr>
            </thead>
            <tbody>
              {#each row.pendingRows as pending (pending.id)}
                <tr>
                  <td class="muted nowrap">{formatDate(pending.occurredDate)}</td>
                  <td>{pending.note || '(không ghi chú)'}</td>
                  <td class="num">{formatSigned(pending.amountMinor, row.currency)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {:else}
          <div class="drift-hint">Không có giao dịch chờ duyệt nào đến ngày đối soát.</div>
        {/if}

        {#if row.gaps.length > 0}
          <div class="drift-hint">
            Nghi thiếu dòng sao kê — chuỗi số dư sau giao dịch của các dòng đã nhập không khớp
            (số âm = thiếu khoản chi, số dương = thiếu khoản thu):
          </div>
          <ul class="drift-gaps">
            {#each row.gaps as gap}
              <li>
                Giữa {formatDate(gap.fromDate)} và {formatDate(gap.toDate)}: thiếu
                <strong class:neg={gap.missingMinor < 0} class:pos={gap.missingMinor > 0}>
                  {formatSigned(gap.missingMinor, row.currency)}
                </strong>
                (số dư sau GD {formatMoney(gap.fromBalanceMinor, row.currency)} → {formatMoney(
                  gap.toBalanceMinor,
                  row.currency
                )})
              </li>
            {/each}
          </ul>
        {/if}

        {#if row.pendingRows.length === 0 && row.gaps.length === 0}
          <div class="drift-hint">
            Chưa thấy dấu hiệu tự động. Kiểm tra sao kê ngày {formatDate(row.asOf)} và các giao
            dịch đã nhập quanh ngày này, hoặc nhập lại số dư đối soát.
          </div>
        {/if}
      </div>
    {/each}
  {/if}
</section>

<div style="display:grid;grid-template-columns:2fr 1fr;gap:20px">
  <section class="panel">
    <h2>Giao dịch gần đây</h2>
    <div class="sub">
      Mới nhất trước; giao dịch chờ duyệt không tính vào số dư. Ngoại tệ hiển thị cả số gốc và
      quy đổi VND.
    </div>
    {#if recent.length === 0}
      <div class="empty">Chưa có giao dịch. <a href="/add">Nhập tay →</a></div>
    {:else}
      <table>
        <thead>
          <tr>
            <th>Ngày</th>
            <th>Nội dung</th>
            <th>Tài khoản</th>
            <th class="num">Số tiền</th>
            <th>Trạng thái</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each recent as txn (txn.id)}
            <tr>
              <td class="muted nowrap">{formatDate(txn.occurredDate)}</td>
              <td>
                {txn.note || '(không ghi chú)'}
                {#if txn.scope === 'business'}
                  <span class="badge scope-business" style="margin-left:6px">DN</span>
                {/if}
                {#if txn.category}<div class="muted" style="font-size:12px">{txn.category}</div>{/if}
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
                <span class="badge {txn.status}">{txn.status === 'pending' ? 'Chờ duyệt' : 'Đã duyệt'}</span>
                {#if txn.flag}<span class="badge flag" style="margin-left:4px">{txn.flag}</span>{/if}
              </td>
              <td>
                <a class="btn secondary small" href={`/transactions?edit=${txn.id}`}>Sửa</a>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    <div style="margin-top:10px">
      <a class="btn secondary small" href="/transactions">Xem tất cả giao dịch →</a>
    </div>
  </section>

  <section class="panel">
    <h2>Top chi tiêu</h2>
    <div class="sub">Tháng này, đã duyệt.</div>
    {#if !summary || summary.top.length === 0}
      <div class="empty">Chưa có dữ liệu.</div>
    {:else}
      <table>
        <tbody>
          {#each summary.top as row (row.name)}
            <tr>
              <td>{row.name}<div class="muted" style="font-size:11px">{row.transactionCount} giao dịch</div></td>
              <td class="num">{formatMoney(row.totalMinor, summary.cashflow.currency)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>
</div>

{#if !isTauri}
  <p class="muted" style="font-size:12px">Dữ liệu trên là mẫu để xem bố cục.</p>
{/if}
