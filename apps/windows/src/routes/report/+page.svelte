<script lang="ts">
  import { onMount } from 'svelte';
  import {
    exportBusinessReport,
    exportSourceFlow,
    getBusinessReport,
    getScopeOverview,
    getSourceFlow,
    isTauri,
    pickSavePath
  } from '$lib/backend';
  import TxnDetails from '$lib/TxnDetails.svelte';
  import {
    accountTypeLabel,
    formatDual,
    formatDualSigned,
    formatMoney,
    formatSigned,
    todayIso
  } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type {
    BusinessReportDto,
    FlowPeriodKind,
    MonthlyScopePointDto,
    SourceFlowPointDto,
    SourceFlowReportDto,
    SourceFlowTransactionDto,
    YearComparisonDto
  } from '$lib/types';

  interface MonthRow {
    month: string;
    currentPersonal: number;
    previousPersonal: number;
    delta: number;
    currentBusiness: number;
    income: number;
    unclassified: number;
  }

  const currentYear = Number(todayIso().slice(0, 4));
  const monthNames = [
    '01',
    '02',
    '03',
    '04',
    '05',
    '06',
    '07',
    '08',
    '09',
    '10',
    '11',
    '12'
  ];

  let year = $state(currentYear);
  let overview = $state<YearComparisonDto | null>(null);
  let rows = $state<MonthRow[]>([]);
  let loadingYear = $state(true);
  let yearError = $state<string | null>(null);
  let yearRequest = 0;

  let businessMonth = $state(todayIso().slice(0, 7));
  let business = $state<BusinessReportDto | null>(null);
  let loadingBusiness = $state(true);
  let businessError = $state<string | null>(null);
  let businessRequest = 0;
  let busy = $state(false);
  let notice = $state<string | null>(null);
  let markReported = $state(true);

  let flowKind = $state<FlowPeriodKind>('week');
  let flowAnchor = $state(todayIso());
  let flow = $state<SourceFlowReportDto | null>(null);
  let loadingFlow = $state(true);
  let flowError = $state<string | null>(null);
  let flowRequest = 0;
  let exportFlowBusy = $state(false);
  let exportFlowError = $state<string | null>(null);

  const yearChoices = $derived(
    Array.from({ length: 6 }, (_, index) => currentYear - index)
  );

  const monthChoices = $derived.by(() => {
    const list: { value: string; label: string }[] = [];
    const [todayYear, todayMonth] = todayIso().slice(0, 7).split('-').map(Number);
    for (let offset = 0; offset < 24; offset += 1) {
      const date = new Date(Date.UTC(todayYear, todayMonth - 1 - offset, 1));
      const value = `${date.getUTCFullYear()}-${String(date.getUTCMonth() + 1).padStart(2, '0')}`;
      list.push({ value, label: `Tháng ${value.slice(5)}/${value.slice(0, 4)}` });
    }
    return list;
  });

  function toRows(current: MonthlyScopePointDto[], previous: MonthlyScopePointDto[]): MonthRow[] {
    const currentByMonth = new Map(current.map((point) => [point.month.slice(5), point]));
    const previousByMonth = new Map(previous.map((point) => [point.month.slice(5), point]));
    const months = [...new Set([...currentByMonth.keys(), ...previousByMonth.keys()])].sort();
    return months.map((month) => {
      const point = currentByMonth.get(month);
      const before = previousByMonth.get(month)?.personalExpenseMinor ?? 0;
      const currentPersonal = point?.personalExpenseMinor ?? 0;
      return {
        month,
        currentPersonal,
        previousPersonal: before,
        delta: currentPersonal - before,
        currentBusiness: point?.businessExpenseMinor ?? 0,
        income: point?.incomeMinor ?? 0,
        unclassified: point?.unclassifiedExpenseMinor ?? 0
      };
    });
  }

  async function loadYear() {
    const request = ++yearRequest;
    loadingYear = true;
    yearError = null;
    overview = null;
    rows = [];
    try {
      const next = await getScopeOverview(year);
      if (request !== yearRequest) return;
      overview = next;
      rows = toRows(next.current, next.previous);
    } catch (err) {
      if (request !== yearRequest) return;
      yearError = message(err);
    } finally {
      if (request === yearRequest) loadingYear = false;
    }
  }

  async function loadBusiness() {
    const request = ++businessRequest;
    loadingBusiness = true;
    businessError = null;
    business = null;
    try {
      const next = await getBusinessReport(businessMonth);
      if (request !== businessRequest) return;
      business = next;
    } catch (err) {
      if (request !== businessRequest) return;
      businessError = message(err);
    } finally {
      if (request === businessRequest) loadingBusiness = false;
    }
  }

  async function exportCsv() {
    if (!isTauri) {
      businessError = 'Chế độ xem trước: xuất file cần app Tauri.';
      return;
    }
    busy = true;
    businessError = null;
    notice = null;
    const month = businessMonth;
    const mark = markReported;
    try {
      const file = await pickSavePath(`chi-phi-doanh-nghiep-${month}.csv`, [
        { name: 'CSV cho kế toán', extensions: ['csv'] }
      ]);
      if (!file) return;
      const updated = await exportBusinessReport({
        month,
        file,
        markReported: mark
      });
      if (businessMonth === month) business = updated;
      notice = mark
        ? `Đã xuất CSV và đánh dấu ${updated.reportedCount} giao dịch là đã gửi kế toán.`
        : 'Đã xuất CSV cho kế toán.';
    } catch (err) {
      businessError = message(err);
    } finally {
      busy = false;
    }
  }

  function parseIsoDay(value: string): Date {
    const [yearPart, monthPart, dayPart] = value.split('-').map(Number);
    return new Date(yearPart, (monthPart || 1) - 1, dayPart || 1);
  }

  function isoDay(date: Date): string {
    return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
  }

  function formatDayLabel(value: string): string {
    const [yearPart, monthPart, dayPart] = value.split('-');
    return `${dayPart}/${monthPart}/${yearPart}`;
  }

  async function loadFlow() {
    const request = ++flowRequest;
    loadingFlow = true;
    flowError = null;
    try {
      const next = await getSourceFlow(flowKind, flowAnchor, flowKind === 'week' ? 8 : 12);
      if (request !== flowRequest) return;
      flow = next;
    } catch (err) {
      if (request !== flowRequest) return;
      flow = null;
      flowError = message(err);
    } finally {
      if (request === flowRequest) loadingFlow = false;
    }
  }

  async function exportFlowCsv() {
    exportFlowError = null;
    notice = null;
    if (!isTauri) {
      exportFlowError = 'Chế độ xem trước: xuất file cần app Tauri.';
      return;
    }
    exportFlowBusy = true;
    try {
      const suffix = flowKind === 'week' ? 'tuan' : 'thang';
      const anchor = flowAnchor || todayIso();
      const file = await pickSavePath(`giao-dich-${suffix}-${anchor}.csv`, [
        { name: 'CSV giao dịch trong kỳ', extensions: ['csv'] }
      ]);
      if (!file) return;
      const label = await exportSourceFlow({ period: flowKind, anchor, file });
      notice = `Đã xuất CSV giao dịch kỳ ${label}: ${file}`;
    } catch (err) {
      exportFlowError = message(err);
    } finally {
      exportFlowBusy = false;
    }
  }

  function chooseFlowKind(next: FlowPeriodKind) {
    if (flowKind === next) return;
    flowKind = next;
    exportFlowError = null;
    loadFlow();
  }

  function shiftFlow(step: -1 | 1) {
    const date = parseIsoDay(flowAnchor);
    if (flowKind === 'week') {
      date.setDate(date.getDate() + step * 7);
    } else {
      date.setDate(1);
      date.setMonth(date.getMonth() + step);
    }
    flowAnchor = isoDay(date);
    loadFlow();
  }

  function jumpFlowToToday() {
    flowAnchor = todayIso();
    loadFlow();
  }

  function pickFlowPeriod(point: SourceFlowPointDto) {
    flowAnchor = point.from;
    loadFlow();
  }

  function flowField(txn: SourceFlowTransactionDto, label: string): string | null {
    const value = txn.details?.fields?.find((field) => field.label === label)?.value?.trim();
    return value || null;
  }

  function flowTitle(txn: SourceFlowTransactionDto): string {
    return (
      flowField(txn, 'Cửa hàng') ??
      txn.businessParty ??
      txn.note ??
      flowField(txn, 'Nội dung') ??
      '(không ghi chú)'
    );
  }

  function isReceiptInvoice(txn: SourceFlowTransactionDto): boolean {
    return txn.details?.kind === 'receipt' || (txn.details?.items?.length ?? 0) > 0;
  }

  function scopeLabel(scope: 'personal' | 'business' | null): string {
    if (scope === 'business') return 'Doanh nghiệp';
    if (scope === 'personal') return 'Cá nhân';
    return '';
  }

  async function acknowledgeWeekReport() {
    await app.acknowledgeReminder();
    await app.refreshReminder();
  }

  function pickYear(next: string) {
    year = Number(next);
    loadYear();
  }

  function pickMonth(next: string) {
    businessMonth = next;
    loadBusiness();
  }

  const currency = $derived(overview?.currency ?? 'VND');

  const totals = $derived.by(() => {
    const sum = (pick: (row: MonthRow) => number) =>
      rows.reduce((total, row) => total + pick(row), 0);
    return {
      currentPersonal: sum((row) => row.currentPersonal),
      previousPersonal: sum((row) => row.previousPersonal),
      delta: sum((row) => row.delta),
      currentBusiness: sum((row) => row.currentBusiness),
      income: sum((row) => row.income),
      unclassified: sum((row) => row.unclassified)
    };
  });

  onMount(() => {
    loadFlow();
    loadYear();
    loadBusiness();
  });
</script>

{#if notice}
  <div class="banner success">{notice}</div>
{/if}

<section class="panel" id="nguon-tien">
  <div class="flow-head">
    <div class="flow-head-text">
      <h2>Nguồn tiền theo tuần / tháng</h2>
      <div class="sub">
        Tiền vào, tiền ra, số dư từng tài khoản và chi tiết từng hóa đơn / giao dịch
        trong kỳ. Chuyển khoản nội bộ đổi số dư tài khoản nhưng không tính là thu nhập
        hay chi tiêu.
      </div>
    </div>
    <div class="report-toolbar flow-toolbar">
      <div class="segmented">
        <button
          class:active={flowKind === 'week'}
          onclick={() => chooseFlowKind('week')}
          aria-pressed={flowKind === 'week'}
        >
          Tuần
        </button>
        <button
          class:active={flowKind === 'month'}
          onclick={() => chooseFlowKind('month')}
          aria-pressed={flowKind === 'month'}
        >
          Tháng
        </button>
      </div>
      <div class="field" style="min-width:150px">
        <label for="flow-anchor">Ngày trong kỳ</label>
        <input
          id="flow-anchor"
          type="date"
          value={flowAnchor}
          onchange={(event) => {
            flowAnchor = event.currentTarget.value || todayIso();
            loadFlow();
          }}
        />
      </div>
      <button class="btn secondary" onclick={() => shiftFlow(-1)} aria-label="Kỳ trước">‹</button>
      <button class="btn secondary" onclick={jumpFlowToToday}>Hôm nay</button>
      <button class="btn secondary" onclick={() => shiftFlow(1)} aria-label="Kỳ sau">›</button>
    </div>
  </div>

  {#if app.reminder?.pending && flow?.kind === 'week' && flow.key === app.reminder.weekKey}
    <div
      class="row-flex"
      style="justify-content:space-between;margin-bottom:14px;gap:12px"
    >
      <div class="sub" style="margin:0">
        Báo cáo cuối tuần này chưa được đánh dấu đã xem.
      </div>
      <button class="btn secondary" onclick={acknowledgeWeekReport}>Đã xem báo cáo</button>
    </div>
  {/if}

  {#if exportFlowError}<div class="error-text" style="margin-bottom:10px">{exportFlowError}</div>{/if}

  {#if loadingFlow}
    <div class="empty">Đang tải…</div>
  {:else if flowError}
    <div class="error-text">{flowError}</div>
    <div class="empty">Không tải được báo cáo nguồn tiền.</div>
  {:else if !flow}
    <div class="empty">Chưa có dữ liệu nguồn tiền.</div>
  {:else}
    <div class="row-flex" style="justify-content:space-between;margin-bottom:12px">
      <div>
        <strong>{flow.label}</strong>
        <span class="muted"> · {formatDayLabel(flow.from)} → {formatDayLabel(flow.to)}</span>
      </div>
      <div class="row-flex" style="flex:none;gap:8px">
        <span class="chip">Chưa duyệt / đã xoá / gộp không tính</span>
        <button
          class="btn secondary small"
          type="button"
          onclick={exportFlowCsv}
          disabled={exportFlowBusy || loadingFlow}
        >
          {exportFlowBusy ? 'Đang xuất…' : 'Xuất CSV giao dịch trong kỳ'}
        </button>
      </div>
    </div>

    <div class="stat-row" style="margin-bottom:16px">
      <div class="stat">
        <div class="label">Tiền vào</div>
        <div class="value pos">{formatMoney(flow.inflowMinor, flow.currency)}</div>
        <div class="note">Không tính chuyển khoản nội bộ</div>
      </div>
      <div class="stat">
        <div class="label">Tiền ra</div>
        <div class="value neg">{formatMoney(flow.outflowMinor, flow.currency)}</div>
        <div class="note">Không tính chuyển khoản nội bộ</div>
      </div>
      <div class="stat">
        <div class="label">Ròng</div>
        <div class="value" class:neg={flow.netMinor < 0} class:pos={flow.netMinor > 0}>
          {formatSigned(flow.netMinor, flow.currency)}
        </div>
        <div class="note">Vào trừ ra trong kỳ</div>
      </div>
      <div class="stat">
        <div class="label">Giao dịch</div>
        <div class="value">{flow.transactionCount}</div>
        <div class="note">Đã duyệt, không gồm chuyển nội bộ</div>
      </div>
    </div>

    <div class="flow-detail-head">
      <h3>Chi tiết hóa đơn &amp; giao dịch trong kỳ</h3>
      <span class="muted">{flow.transactions.length} giao dịch</span>
    </div>
    {#if flow.transactions.length === 0}
      <div class="empty">Không có hóa đơn / giao dịch đã duyệt nào trong kỳ.</div>
    {:else}
      <div class="flow-txns">
        <table>
          <thead>
            <tr>
              <th>Ngày</th>
              <th>Hóa đơn / nội dung</th>
              <th>Phân loại</th>
              <th>Tài khoản</th>
              <th class="num">Số tiền</th>
            </tr>
          </thead>
          <tbody>
            {#each flow.transactions as txn (txn.id)}
              <tr>
                <td class="muted nowrap">{formatDayLabel(txn.occurredDate)}</td>
                <td>
                  <div class="flow-txn-title">
                    <strong>{flowTitle(txn)}</strong>
                    {#if isReceiptInvoice(txn)}
                      <span class="badge confirmed">Hóa đơn</span>
                    {/if}
                    {#if txn.invoiceNumber}
                      <span class="muted flow-invoice-no">Số HĐ {txn.invoiceNumber}</span>
                    {/if}
                  </div>
                  {#if txn.note && txn.note !== flowTitle(txn)}
                    <div class="sub flow-txn-note">{txn.note}</div>
                  {/if}
                  {#if txn.details}
                    <TxnDetails
                      details={txn.details}
                      currency={txn.currency}
                      transactionId={txn.id}
                      hasReceiptImage={txn.hasReceiptImage}
                      open
                    />
                  {/if}
                </td>
                <td>
                  {txn.categoryName ?? '—'}
                  {#if scopeLabel(txn.scope)}
                    <div class="muted flow-scope">{scopeLabel(txn.scope)}</div>
                  {/if}
                </td>
                <td>{txn.accountName}</td>
                <td
                  class="num"
                  class:neg={txn.amountMinor < 0}
                  class:pos={txn.amountMinor > 0}
                >
                  {formatDualSigned(txn.amountMinor, txn.currency, txn.baseAmountMinor)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}

    <h3>Theo tài khoản</h3>
    {#if flow.accounts.length === 0}
      <div class="empty">Chưa có tài khoản nào đang dùng.</div>
    {:else}
      <table>
        <thead>
          <tr>
            <th>Tài khoản</th>
            <th class="num">Đầu kỳ</th>
            <th class="num">Vào</th>
            <th class="num">Ra</th>
            <th class="num">Ròng</th>
            <th class="num">Cuối kỳ</th>
            <th class="num">Giao dịch</th>
          </tr>
        </thead>
        <tbody>
          {#each flow.accounts as account (account.accountId)}
            <tr>
              <td>
                <strong>{account.name}</strong>
                <span class="muted">
                  · {accountTypeLabel(account.accountType)} · {account.currency}
                </span>
                {#if account.currency !== flow.currency}
                  <div class="sub" style="margin:2px 0 0">
                    Quy đổi: vào {formatMoney(account.inflowBaseMinor, flow.currency)} · ra
                    {formatMoney(account.outflowBaseMinor, flow.currency)}
                  </div>
                {/if}
              </td>
              <td class="num">{formatMoney(account.openingMinor, account.currency)}</td>
              <td class="num pos">{formatMoney(account.inflowMinor, account.currency)}</td>
              <td class="num neg">
                {formatSigned(-account.outflowMinor, account.currency)}
              </td>
              <td
                class="num"
                class:neg={account.netMinor < 0}
                class:pos={account.netMinor > 0}
              >
                {formatSigned(account.netMinor, account.currency)}
              </td>
              <td class="num">
                <strong>{formatMoney(account.closingMinor, account.currency)}</strong>
              </td>
              <td class="num">{account.transactionCount}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}

    <h3>Thu nhập theo nguồn</h3>
    {#if flow.incomeSources.length === 0}
      <div class="empty">Không có khoản thu nhập nào trong kỳ.</div>
    {:else}
      <table>
        <thead>
          <tr>
            <th>Nguồn thu</th>
            <th class="num">Giao dịch</th>
            <th class="num">Tổng</th>
          </tr>
        </thead>
        <tbody>
          {#each flow.incomeSources as source (source.categoryId ?? 'none')}
            <tr>
              <td><strong>{source.name}</strong></td>
              <td class="num">{source.transactionCount}</td>
              <td class="num pos">{formatMoney(source.totalMinor, flow.currency)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}

    <h3>Lịch sử các kỳ</h3>
    {#if flow.history.length === 0}
      <div class="empty">Chưa có lịch sử kỳ trước.</div>
    {:else}
      <table>
        <thead>
          <tr>
            <th>Kỳ</th>
            <th class="num">Tiền vào</th>
            <th class="num">Tiền ra</th>
            <th class="num">Ròng</th>
            <th class="num">Giao dịch</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each flow.history as point (point.key)}
            <tr class:flow-current={point.key === flow.key}>
              <td><strong>{point.label}</strong></td>
              <td class="num pos">{formatMoney(point.inflowMinor, flow.currency)}</td>
              <td class="num neg">{formatMoney(point.outflowMinor, flow.currency)}</td>
              <td
                class="num"
                class:neg={point.netMinor < 0}
                class:pos={point.netMinor > 0}
              >
                {formatSigned(point.netMinor, flow.currency)}
              </td>
              <td class="num">{point.transactionCount}</td>
              <td>
                {#if point.key !== flow.key}
                  <button class="btn secondary" onclick={() => pickFlowPeriod(point)}>
                    Xem
                  </button>
                {:else}
                  <span class="badge confirmed">Đang xem</span>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  {/if}
</section>

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Cá nhân theo năm</h2>
      <div class="sub">
        So sánh chi tiêu cá nhân từng tháng với cùng kỳ năm trước. Chi phí doanh nghiệp
        tách riêng để không làm sai bức tranh chi tiêu gia đình.
      </div>
    </div>
    <div class="field" style="min-width:130px">
      <label for="report-year">Năm</label>
      <select id="report-year" value={String(year)} onchange={(event) => pickYear(event.currentTarget.value)}>
        {#each yearChoices as choice (choice)}
          <option value={String(choice)}>{choice}</option>
        {/each}
      </select>
    </div>
  </div>

  {#if yearError}<div class="error-text">{yearError}</div>{/if}

  {#if loadingYear}
    <div class="empty">Đang tải…</div>
  {:else if yearError}
    <div class="empty">Không tải được báo cáo năm {year}.</div>
  {:else if rows.length === 0}
    <div class="empty">Chưa có giao dịch đã duyệt trong năm {year}.</div>
  {:else}
    <div class="stat-row" style="margin-bottom:16px">
      <div class="stat">
        <div class="label">Chi cá nhân {year}</div>
        <div class="value">{formatMoney(totals.currentPersonal, currency)}</div>
        <div class="note">Năm {year - 1}: {totals.previousPersonal > 0 ? formatMoney(totals.previousPersonal, currency) : '—'}</div>
      </div>
      <div class="stat">
        <div class="label">Chênh lệch cùng kỳ</div>
        <div class="value" class:neg={totals.delta > 0} class:pos={totals.delta < 0}>
          {totals.previousPersonal > 0 ? formatMoney(totals.delta, currency) : '—'}
        </div>
        <div class="note">
          {#if totals.previousPersonal > 0}
            {((totals.delta / totals.previousPersonal) * 100).toFixed(0)}% so với năm trước
          {:else}
            Chưa có dữ liệu năm trước
          {/if}
        </div>
      </div>
      <div class="stat">
        <div class="label">Chi doanh nghiệp {year}</div>
        <div class="value" style="color:#0a84ff">
          {formatMoney(totals.currentBusiness, currency)}
        </div>
        <div class="note">Gửi kế toán theo từng tháng</div>
      </div>
      <div class="stat">
        <div class="label">Chưa phân loại</div>
        <div class="value">{formatMoney(totals.unclassified, currency)}</div>
        <div class="note">
          {#if totals.unclassified > 0}
            <a href="/pending#unclassified">Phân loại ngay →</a>
          {:else}
            Đã phân loại hết
          {/if}
        </div>
      </div>
    </div>

    <table>
      <thead>
        <tr>
          <th>Tháng</th>
          <th class="num">Cá nhân {year}</th>
          <th class="num">Cá nhân {year - 1}</th>
          <th class="num">Chênh lệch</th>
          <th class="num">Doanh nghiệp</th>
          <th class="num">Thu nhập</th>
          <th class="num">Chưa loại</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.month)}
          <tr>
            <td><strong>{row.month}</strong></td>
            <td class="num">{formatMoney(row.currentPersonal, currency)}</td>
            <td class="num muted">{row.previousPersonal > 0 ? formatMoney(row.previousPersonal, currency) : '—'}</td>
            <td class="num" class:neg={row.previousPersonal > 0 && row.delta > 0} class:pos={row.previousPersonal > 0 && row.delta < 0}>
              {row.previousPersonal > 0 ? formatMoney(row.delta, currency) : '—'}
            </td>
            <td class="num" style="color:#0a84ff">{formatMoney(row.currentBusiness, currency)}</td>
            <td class="num pos">{formatMoney(row.income, currency)}</td>
            <td class="num muted">{formatMoney(row.unclassified, currency)}</td>
          </tr>
        {/each}
      </tbody>
      <tfoot>
        <tr>
          <td><strong>Tổng</strong></td>
          <td class="num"><strong>{formatMoney(totals.currentPersonal, currency)}</strong></td>
          <td class="num muted">{totals.previousPersonal > 0 ? formatMoney(totals.previousPersonal, currency) : '—'}</td>
          <td class="num" class:neg={totals.previousPersonal > 0 && totals.delta > 0} class:pos={totals.previousPersonal > 0 && totals.delta < 0}>
            {totals.previousPersonal > 0 ? formatMoney(totals.delta, currency) : '—'}
          </td>
          <td class="num" style="color:#0a84ff">
            {formatMoney(totals.currentBusiness, currency)}
          </td>
          <td class="num pos">{formatMoney(totals.income, currency)}</td>
          <td class="num muted">{formatMoney(totals.unclassified, currency)}</td>
        </tr>
      </tfoot>
    </table>
  {/if}
</section>

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Chi phí doanh nghiệp gửi kế toán</h2>
      <div class="sub">
        Chỉ gồm khoản chi đã duyệt, không tính chuyển khoản nội bộ. VAT đã bao gồm
        trong tổng thanh toán. Dòng ngoại tệ hiển thị cả số gốc và quy đổi VND; CSV có thêm
        cột tiền gốc và tỷ giá.
      </div>
    </div>
    <div class="report-toolbar" style="margin-bottom:0">
      <div class="field" style="min-width:150px">
        <label for="business-month">Tháng</label>
        <select
          id="business-month"
          value={businessMonth}
          onchange={(event) => pickMonth(event.currentTarget.value)}
          disabled={busy}
        >
          {#each monthChoices as choice (choice.value)}
            <option value={choice.value}>{choice.label}</option>
          {/each}
        </select>
      </div>
      <div class="field checkbox" style="padding-top:0">
        <input id="mark-reported" type="checkbox" bind:checked={markReported} disabled={busy} />
        <label for="mark-reported">Đánh dấu đã gửi</label>
      </div>
      <button class="btn" onclick={exportCsv} disabled={busy || !business || business.rowCount === 0}>
        {busy ? 'Đang xuất…' : 'Xuất CSV cho kế toán'}
      </button>
    </div>
  </div>

  {#if businessError}<div class="error-text">{businessError}</div>{/if}

  {#if loadingBusiness}
    <div class="empty">Đang tải…</div>
  {:else if businessError}
    <div class="empty">Không tải được chi phí doanh nghiệp tháng {businessMonth}.</div>
  {:else if !business || business.rowCount === 0}
    <div class="empty">
      Chưa có khoản chi doanh nghiệp nào trong tháng {businessMonth}. Đánh dấu giao dịch là
      “Doanh nghiệp” khi nhập hoặc ở trang Duyệt &amp; phân loại.
    </div>
  {:else}
    <div class="stat-row" style="margin-bottom:16px">
      <div class="stat">
        <div class="label">Tổng thanh toán</div>
        <div class="value">{formatMoney(business.totalMinor, business.currency)}</div>
        <div class="note">{business.rowCount} khoản chi</div>
      </div>
      <div class="stat">
        <div class="label">Trong đó VAT</div>
        <div class="value">{formatMoney(business.vatMinor, business.currency)}</div>
        <div class="note">
          Tiền hàng: {formatMoney(business.totalMinor - business.vatMinor, business.currency)}
        </div>
      </div>
      <div class="stat">
        <div class="label">Cần hoàn ứng</div>
        <div class="value">{formatMoney(business.reimbursableMinor, business.currency)}</div>
        <div class="note">Ứng lương / chi hộ nhân viên</div>
      </div>
      <div class="stat">
        <div class="label">Đã gửi kế toán</div>
        <div class="value">{business.reportedCount}/{business.rowCount}</div>
        <div class="note">Xuất CSV sẽ đánh dấu nếu chọn</div>
      </div>
    </div>

    <table>
      <thead>
        <tr>
          <th>Ngày</th>
          <th>Diễn giải</th>
          <th>Nhóm chi phí</th>
          <th>Nhà cung cấp / nhân viên</th>
          <th>Số HĐ</th>
          <th class="num">VAT</th>
          <th class="num">Tổng</th>
          <th>Hoàn ứng</th>
          <th>Kế toán</th>
        </tr>
      </thead>
      <tbody>
        {#each business.rows as row (row.id)}
          <tr>
            <td class="muted nowrap">{row.occurredDate.slice(8)}/{row.occurredDate.slice(5, 7)}</td>
            <td>
              {row.note || '(không ghi chú)'}
              <TxnDetails
                details={row.details}
                currency={row.currency}
                transactionId={row.id}
                hasReceiptImage={row.hasReceiptImage}
              />
            </td>
            <td class="muted">{row.categoryName ?? '—'}</td>
            <td>{row.businessParty ?? '—'}</td>
            <td class="muted">{row.invoiceNumber ?? '—'}</td>
            <td class="num">
              {#if row.vatMinor > 0}
                {formatDual(row.vatMinor, row.currency, row.vatBaseMinor, business.currency)}
              {:else}
                —
              {/if}
            </td>
            <td class="num">
              {formatDual(-row.amountMinor, row.currency, -row.baseAmountMinor, business.currency)}
            </td>
            <td>{row.reimbursable ? 'Có' : '—'}</td>
            <td>
              {#if row.reportedAt}
                <span class="badge confirmed">Đã gửi</span>
              {:else}
                <span class="badge pending">Chưa gửi</span>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
      <tfoot>
        <tr>
          <td colspan="5"><strong>Tổng cộng</strong></td>
          <td class="num"><strong>{formatMoney(business.vatMinor, business.currency)}</strong></td>
          <td class="num">
            <strong>{formatMoney(business.totalMinor, business.currency)}</strong>
          </td>
          <td colspan="2">
            {formatMoney(business.reimbursableMinor, business.currency)}
          </td>
        </tr>
      </tfoot>
    </table>
  {/if}
</section>

{#if !isTauri}
  <p class="muted" style="font-size:12px">Dữ liệu trên là mẫu để xem bố cục báo cáo.</p>
{/if}

<style>
  h3 {
    margin: 22px 0 8px;
    font-size: 13px;
    font-weight: 650;
    color: var(--ink);
  }

  tr.flow-current {
    background: var(--brand-soft);
  }

  .flow-head {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px 20px;
    flex-wrap: wrap;
    margin-bottom: 14px;
  }

  .flow-head-text {
    flex: 1 1 300px;
    min-width: 0;
  }

  .flow-head-text .sub {
    margin-bottom: 0;
  }

  .flow-toolbar {
    margin-bottom: 0;
  }

  .flow-detail-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .flow-detail-head .muted {
    font-size: 12px;
  }

  .flow-txns {
    overflow-x: auto;
    margin-bottom: 6px;
  }

  .flow-txns > table {
    min-width: 760px;
  }

  .flow-txns > table > tbody > tr > td {
    vertical-align: top;
  }

  .flow-txn-title {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .flow-invoice-no,
  .flow-scope,
  .flow-txn-note {
    font-size: 11.5px;
  }

  .flow-txn-note {
    margin: 2px 0 0;
  }
</style>
