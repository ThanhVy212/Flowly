<script lang="ts">
  import { onMount } from 'svelte';
  import {
    createBackup,
    importPreview,
    importStatement,
    isTauri,
    listAccounts,
    listImportBatches,
    pickFile,
    pickSavePath,
    saveStatementProfile,
    statementHead,
    undoImport
  } from '$lib/backend';
  import TxnDetails from '$lib/TxnDetails.svelte';
  import { formatDate, formatMoney, todayIso } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type {
    AccountDto,
    AmountConvention,
    ImportBatchDto,
    ImportPreviewDto,
    ImportReportDto,
    StatementHeadDto
  } from '$lib/types';

  let accounts = $state<AccountDto[]>([]);
  let batches = $state<ImportBatchDto[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let accountId = $state('');
  let csvPath = $state('');
  let profilePath = $state('');
  let autoConfirm = $state(false);
  let categorize = $state(true);

  let preview = $state<ImportPreviewDto | null>(null);
  let report = $state<ImportReportDto | null>(null);

  // Column mapping ("Tạo profile từ file").
  let head = $state<StatementHeadDto | null>(null);
  let headBusy = $state(false);
  let mapBank = $state('');
  let mapSkipRows = $state(0);
  let mapDelimiter = $state(',');
  let mapConvention = $state<AmountConvention>('debit_credit');
  let mapDate = $state('');
  let mapDescription = $state('');
  let mapAmount = $state('');
  let mapDebit = $state('');
  let mapCredit = $state('');
  let mapBalance = $state('');
  let mapReference = $state('');
  let mapPath = $state('');
  let mapSavedPath = $state<string | null>(null);
  let mapBusy = $state(false);
  let mapError = $state<string | null>(null);

  let backupPassword = $state('');
  let backupPath = $state('');

  const currentCurrency = $derived(
    accounts.find((account) => account.id === accountId)?.currency ?? 'VND'
  );

  let headerColumns = $derived.by(() => {
    const row = head?.rows[mapSkipRows] ?? [];
    return row.map((cell, index) => ({
      index,
      value: cell.trim(),
      label: `${columnLetter(index)} — ${cell.trim() || '(trống)'}`
    }));
  });
  let columnOptions = $derived(headerColumns.filter((column) => column.value !== ''));
  let mapMaxRows = $derived(Math.max(0, (head?.rows.length ?? 1) - 1));
  let mapColumnCount = $derived(
    Math.min(30, Math.max(1, ...(head?.rows ?? [[]]).map((row) => row.length)))
  );

  function columnLetter(index: number): string {
    let label = '';
    let value = index;
    while (value >= 0) {
      label = String.fromCharCode(65 + (value % 26)) + label;
      value = Math.floor(value / 26) - 1;
    }
    return label;
  }

  function normalizeHeader(value: string): string {
    return value
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .replace(/[đĐ]/g, 'd')
      .toLowerCase()
      .trim();
  }

  /** Fills the column pickers from the current header row by header name; the
   * user can still change every pick before saving. */
  function guessColumns() {
    const find = (pattern: RegExp): string =>
      columnOptions.find((column) => pattern.test(normalizeHeader(column.value)))?.value ?? '';
    mapDate = find(/\bngay\b|\bdate\b/);
    mapDescription = find(/dien giai|noi dung|mo ta|description|remark|memo/);
    mapDebit = find(/ghi no|debit|phat sinh no/);
    mapCredit = find(/ghi co|credit|phat sinh co/);
    mapAmount = find(/so tien|amount|gia tri/);
    mapBalance = find(/so du|balance/);
    mapReference = find(/ma gd|ma giao dich|reference|\bref\b|so tham chieu/);
  }

  function guessBankName(path: string): string {
    const base = path.split(/[\\/]/).pop() ?? '';
    return base
      .replace(/\.[^.]+$/, '')
      .replace(/[-_]+/g, ' ')
      .replace(/\s+/g, ' ')
      .trim();
  }

  function clearHead() {
    head = null;
    mapSavedPath = null;
    mapError = null;
  }

  /** First row with at least two filled cells is usually the header; preamble
   * lines such as "Sao kê ACB" only fill one cell. The user can still click
   * another row. */
  function guessHeaderRow(rows: string[][]): number {
    const index = rows.findIndex(
      (row) => row.filter((cell) => cell.trim() !== '').length >= 2
    );
    return index >= 0 ? index : 0;
  }

  function applyHead(next: StatementHeadDto, keepDelimiter: boolean) {
    head = next;
    mapSkipRows = guessHeaderRow(next.rows);
    mapSavedPath = null;
    if (!keepDelimiter && next.delimiter) mapDelimiter = next.delimiter;
    guessColumns();
  }

  async function loadHead() {
    mapError = null;
    if (!isTauri) {
      mapError = 'Chế độ xem trước: đọc file cần app Tauri.';
      return;
    }
    if (!csvPath) {
      mapError = 'Chọn file sao kê ở trên trước.';
      return;
    }
    headBusy = true;
    try {
      const next = await statementHead({ file: csvPath, maxRows: 12 });
      if (!mapBank.trim()) mapBank = guessBankName(csvPath);
      applyHead(next, false);
    } catch (err) {
      head = null;
      mapError = message(err);
    } finally {
      headBusy = false;
    }
  }

  async function changeDelimiter() {
    mapSavedPath = null;
    if (!head || head.format !== 'csv' || !csvPath) return;
    headBusy = true;
    mapError = null;
    try {
      const next = await statementHead({
        file: csvPath,
        maxRows: 12,
        delimiter: mapDelimiter
      });
      applyHead(next, true);
    } catch (err) {
      mapError = message(err);
    } finally {
      headBusy = false;
    }
  }

  function setSkipRows(value: number) {
    if (!Number.isFinite(value)) return;
    mapSkipRows = Math.min(Math.max(0, Math.floor(value)), mapMaxRows);
    mapSavedPath = null;
    guessColumns();
  }

  function pickHeaderRow(row: number) {
    mapSkipRows = row;
    mapSavedPath = null;
    guessColumns();
  }

  async function chooseMapPath() {
    try {
      const slug = normalizeHeader(mapBank)
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-+|-+$/g, '');
      const file = await pickSavePath(`${slug || 'statement'}.toml`, [
        { name: 'Profile TOML', extensions: ['toml'] }
      ]);
      if (file) mapPath = file;
    } catch (err) {
      mapError = message(err);
    }
  }

  async function saveProfileAndPreview() {
    mapError = null;
    mapSavedPath = null;
    if (!isTauri) {
      mapError = 'Chế độ xem trước: lưu profile cần app Tauri.';
      return;
    }
    if (!head) {
      mapError = 'Bấm “Đọc dòng đầu của file” trước.';
      return;
    }
    if (!mapBank.trim()) {
      mapError = 'Nhập tên ngân hàng (dùng để đặt tên profile).';
      return;
    }
    if (!mapDate) {
      mapError = 'Chọn cột Ngày.';
      return;
    }
    const debitCredit = mapConvention === 'debit_credit';
    if (debitCredit) {
      if (!mapDebit || !mapCredit) {
        mapError = 'Chọn cả cột Ghi nợ và Ghi có.';
        return;
      }
    } else if (!mapAmount) {
      mapError = 'Chọn cột Số tiền.';
      return;
    }
    mapBusy = true;
    try {
      const saved = await saveStatementProfile({
        path: mapPath,
        bank: mapBank,
        delimiter: head.format === 'csv' ? mapDelimiter : null,
        skipRows: mapSkipRows,
        amountConvention: mapConvention,
        date: mapDate,
        description: mapDescription || null,
        amount: debitCredit ? null : mapAmount || null,
        debit: debitCredit ? mapDebit || null : null,
        credit: debitCredit ? mapCredit || null : null,
        balance: mapBalance || null,
        reference: mapReference || null
      });
      profilePath = saved;
      mapSavedPath = saved;
      await doPreview();
    } catch (err) {
      mapError = message(err);
    } finally {
      mapBusy = false;
    }
  }

  function resetPreview() {
    preview = null;
    report = null;
  }

  function onAccountChange() {
    resetPreview();
    error = null;
    notice = null;
  }

  function onCsvInput() {
    clearHead();
    resetPreview();
    error = null;
    notice = null;
  }

  function onProfileInput() {
    resetPreview();
    error = null;
    notice = null;
  }

  async function loadBatches() {
    try {
      batches = await listImportBatches(50);
    } catch (err) {
      error = message(err);
    }
  }

  async function load() {
    loading = true;
    error = null;
    try {
      [accounts, batches] = await Promise.all([listAccounts(), listImportBatches(50)]);
      if (!accountId || !accounts.some((account) => account.id === accountId)) {
        accountId = accounts[0]?.id ?? '';
      }
      if (!profilePath && typeof localStorage !== 'undefined') {
        profilePath = localStorage.getItem('xu-last-profile') ?? '';
      }
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  function accountName(id: string | null): string {
    if (!id) return '—';
    return accounts.find((account) => account.id === id)?.name ?? '(tài khoản đã xoá)';
  }

  function formatImportedAt(value: string): string {
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return value;
    return date.toLocaleString('vi-VN', {
      day: '2-digit',
      month: '2-digit',
      year: 'numeric',
      hour: '2-digit',
      minute: '2-digit'
    });
  }

  function batchStatusLabel(status: string): string {
    switch (status) {
      case 'completed':
        return 'Hoàn tất';
      case 'undone':
        return 'Đã hoàn tác';
      case 'failed':
        return 'Lỗi';
      case 'partial':
        return 'Một phần';
      default:
        return status;
    }
  }

  async function undoBatch(batch: ImportBatchDto) {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: hoàn tác nhập cần app Tauri.';
      return;
    }
    if (batch.liveCount <= 0) {
      error = 'Đợt nhập này không còn giao dịch nào đang sống để hoàn tác.';
      return;
    }
    const label = batch.fileName || `batch ${batch.id.slice(0, 8)}…`;
    if (
      !window.confirm(
        `Hoàn tác đợt nhập “${label}”? ${batch.liveCount} giao dịch còn sống sẽ bị xoá mềm (vẫn giữ trong backup). Giao dịch chờ duyệt/đã sửa tay vẫn nằm trong đợt này.`
      )
    ) {
      return;
    }
    busy = true;
    try {
      const count = await undoImport(batch.id);
      notice = `Đã hoàn tác đợt nhập “${label}”: xoá mềm ${count} giao dịch.`;
      report = null;
      preview = null;
      await loadBatches();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function chooseCsv() {
    error = null;
    notice = null;
    try {
      const file = await pickFile([
        { name: 'Sao kê CSV / Excel', extensions: ['csv', 'txt', 'xlsx', 'xls', 'xlsb', 'ods'] }
      ]);
      if (file) {
        csvPath = file;
        resetPreview();
        clearHead();
      }
    } catch (err) {
      error = message(err);
    }
  }

  async function chooseProfile() {
    error = null;
    notice = null;
    try {
      const file = await pickFile([{ name: 'Profile TOML', extensions: ['toml'] }]);
      if (file) {
        profilePath = file;
        resetPreview();
      }
    } catch (err) {
      error = message(err);
    }
  }

  function validate(): boolean {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: nhập sao kê cần app Tauri.';
      return false;
    }
    if (!accountId) {
      error = 'Chọn tài khoản nhận giao dịch.';
      return false;
    }
    if (!csvPath) {
      error = 'Chọn file sao kê CSV hoặc Excel.';
      return false;
    }
    if (!profilePath) {
      error = 'Chọn profile TOML mô tả cột của sao kê (hoặc tạo profile từ file bên dưới).';
      return false;
    }
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('xu-last-profile', profilePath);
    }
    return true;
  }

  async function doPreview() {
    if (!validate()) return;
    busy = true;
    preview = null;
    report = null;
    try {
      preview = await importPreview({ file: csvPath, accountId, profilePath });
    } catch (err) {
      preview = null;
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function doImport() {
    if (!validate()) return;
    busy = true;
    report = null;
    try {
      report = await importStatement({
        file: csvPath,
        accountId,
        profilePath,
        confirm: autoConfirm,
        categorize
      });
      notice = `Đã nhập batch ${report.batchId.slice(0, 8)}…: ${report.inserted} mới, ${report.skippedDuplicates} trùng bỏ qua, ${report.failed} lỗi.`;
      preview = null;
      await load();
      await app.refreshStatus();
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function chooseBackupPath() {
    error = null;
    notice = null;
    try {
      const name = `xu-backup-${todayIso()}.xubk`;
      const file = await pickSavePath(name, [{ name: 'Xu backup', extensions: ['xubk'] }]);
      if (file) backupPath = file;
    } catch (err) {
      error = message(err);
    }
  }

  async function doBackup() {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: tạo backup cần app Tauri.';
      return;
    }
    if (!backupPath) {
      error = 'Chọn nơi lưu file backup.';
      return;
    }
    if (backupPassword.length < 12) {
      error = 'Mật khẩu backup phải dài ít nhất 12 ký tự.';
      return;
    }
    busy = true;
    try {
      const info = await createBackup({ file: backupPath, password: backupPassword });
      notice = `Đã tạo backup: ${info.transactionCount} giao dịch, tạo lúc ${info.createdAt}.`;
      backupPassword = '';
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
  <h2>Nhập sao kê ngân hàng</h2>
  <div class="sub">
    Đọc CSV hoặc Excel (.xlsx/.xls/.ods, lấy sheet đầu tiên) theo profile TOML trong <code>packs/vn/statements/</code>. Luôn xem trước trước khi nhập.
  </div>

  {#if loading}
    <div class="empty">Đang tải tài khoản…</div>
  {:else if accounts.length === 0}
    <div class="empty">Chưa có tài khoản. <a href="/">Tạo tài khoản trước</a>.</div>
  {:else}
    <div class="form-grid">
      <div class="field">
        <label for="imp-account">Tài khoản nhận</label>
        <select id="imp-account" bind:value={accountId} onchange={onAccountChange}>
          {#each accounts as account (account.id)}
            <option value={account.id}>{account.name} ({account.currency})</option>
          {/each}
        </select>
      </div>
      <div class="field">
        <label for="imp-csv">File sao kê</label>
        <div class="row-flex">
          <input
            id="imp-csv"
            bind:value={csvPath}
            placeholder="chọn file .csv / .xlsx"
            oninput={onCsvInput}
          />
          <button class="btn secondary small" onclick={chooseCsv} type="button">Chọn…</button>
        </div>
      </div>
      <div class="field">
        <label for="imp-profile">Profile TOML</label>
        <div class="row-flex">
          <input
            id="imp-profile"
            bind:value={profilePath}
            placeholder="packs\\vn\\statements\\acb-csv.toml"
            oninput={onProfileInput}
          />
          <button class="btn secondary small" onclick={chooseProfile} type="button">Chọn…</button>
        </div>
      </div>
      <div class="field checkbox">
        <input id="imp-confirm" type="checkbox" bind:checked={autoConfirm} />
        <label for="imp-confirm" style="padding-top:0">Duyệt ngay (bỏ trống = chờ duyệt)</label>
      </div>
      <div class="field checkbox">
        <input id="imp-categorize" type="checkbox" bind:checked={categorize} />
        <label for="imp-categorize" style="padding-top:0">Tự phân loại</label>
      </div>
    </div>

    {#if currentCurrency !== 'VND'}
      <div class="hint-line warn-text" style="margin-top:10px">
        Sao kê của tài khoản ngoại tệ ({currentCurrency}) chưa nhập tự động được vì thiếu tỷ
        giá cho từng dòng — hãy nhập tay ở màn Nhập giao dịch hoặc chọn tài khoản VND.
      </div>
    {/if}

    {#if !profilePath}
      <div class="sub">
        Chưa có profile? Mở <strong>Tạo profile từ file (map cột)</strong> bên dưới để chọn cột
        từ file sao kê và lưu lại.
      </div>
    {/if}

    <div class="actions">
      <button class="btn secondary" onclick={doPreview} disabled={busy}>Xem trước</button>
      <button class="btn" onclick={doImport} disabled={busy}>Nhập vào sổ</button>
    </div>
  {/if}
</section>

{#if !loading && accounts.length > 0}
  <section class="panel">
    <details>
      <summary>
        <strong>Tạo profile từ file (map cột)</strong> — cho sao kê CSV/Excel chưa có profile
      </summary>
      <div class="sub">
        Đọc vài dòng đầu của file đã chọn, chọn dòng tiêu đề rồi chọn cột Ngày, Số tiền (hoặc
        Ghi nợ + Ghi có), Nội dung, Số dư. Lưu thành file TOML để dùng lại cho các kỳ sau.
      </div>
      <div class="actions">
        <button
          class="btn secondary"
          type="button"
          onclick={loadHead}
          disabled={headBusy || !csvPath}
        >
          {headBusy ? 'Đang đọc…' : 'Đọc dòng đầu của file'}
        </button>
      </div>
      {#if !csvPath}
        <div class="sub">Chọn file sao kê ở khung trên trước.</div>
      {/if}
      {#if mapError}<div class="error-text">{mapError}</div>{/if}

      {#if head}
        <div class="sub">
          Định dạng
          <strong>
            {head.format === 'excel'
              ? 'Excel (sheet đầu tiên)'
              : `CSV (dấu phân cách ${head.delimiter === 'tab' ? 'Tab' : head.delimiter})`}
          </strong>
          — hiện {head.rows.length} dòng đầu. Bấm <em>Chọn</em> ở dòng tiêu đề.
        </div>
        <div class="table-scroll">
          <table class="map-table">
            <thead>
              <tr>
                <th>Chọn</th>
                {#each Array(mapColumnCount) as _, column (column)}
                  <th>{columnLetter(column)}</th>
                {/each}
              </tr>
            </thead>
            <tbody>
              {#each head.rows as row, rowIndex (rowIndex)}
                <tr class:picked-row={rowIndex === mapSkipRows}>
                  <td>
                    <button
                      class="btn secondary small"
                      type="button"
                      onclick={() => pickHeaderRow(rowIndex)}
                    >
                      {rowIndex === mapSkipRows ? 'Tiêu đề ✓' : `Chọn dòng ${rowIndex + 1}`}
                    </button>
                  </td>
                  {#each Array(mapColumnCount) as _, column (column)}
                    <td>{row[column] ?? ''}</td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if columnOptions.length === 0}
          <div class="error-text">
            Dòng tiêu đề đang trống — chọn dòng khác hoặc nhập số dòng bỏ qua.
          </div>
        {/if}

        <div class="form-grid">
          <div class="field">
            <label for="map-bank">Tên ngân hàng (cho profile)</label>
            <input id="map-bank" bind:value={mapBank} placeholder="VD: ACB" />
          </div>
          <div class="field">
            <label for="map-skip">Bỏ qua N dòng đầu (tiêu đề ở dòng N+1)</label>
            <input
              id="map-skip"
              type="number"
              min="0"
              max={mapMaxRows}
              value={mapSkipRows}
              oninput={(event) =>
                setSkipRows((event.currentTarget as HTMLInputElement).valueAsNumber)}
            />
          </div>
          {#if head.format === 'csv'}
            <div class="field">
              <label for="map-delim">Dấu phân cách</label>
              <select
                id="map-delim"
                value={mapDelimiter}
                onchange={(event) => {
                  mapDelimiter = (event.currentTarget as HTMLSelectElement).value;
                  changeDelimiter();
                }}
              >
                <option value=",">Dấu phẩy (,)</option>
                <option value=";">Chấm phẩy (;)</option>
                <option value="tab">Tab</option>
                <option value="|">Gạch đứng (|)</option>
              </select>
            </div>
          {/if}
          <div class="field">
            <label for="map-conv">Kiểu cột số tiền</label>
            <select id="map-conv" bind:value={mapConvention}>
              <option value="debit_credit">Hai cột Ghi nợ (chi) / Ghi có (thu)</option>
              <option value="signed">Một cột Số tiền có dấu (+ thu / − chi)</option>
              <option value="absolute_debit">Một cột Số tiền luôn là chi</option>
            </select>
          </div>
          <div class="field">
            <label for="map-date">Cột Ngày (bắt buộc)</label>
            <select id="map-date" bind:value={mapDate}>
              <option value="">— chọn cột —</option>
              {#each columnOptions as column (column.index)}
                <option value={column.value}>{column.label}</option>
              {/each}
            </select>
          </div>
          {#if mapConvention === 'debit_credit'}
            <div class="field">
              <label for="map-debit">Cột Ghi nợ / chi (bắt buộc)</label>
              <select id="map-debit" bind:value={mapDebit}>
                <option value="">— chọn cột —</option>
                {#each columnOptions as column (column.index)}
                  <option value={column.value}>{column.label}</option>
                {/each}
              </select>
            </div>
            <div class="field">
              <label for="map-credit">Cột Ghi có / thu (bắt buộc)</label>
              <select id="map-credit" bind:value={mapCredit}>
                <option value="">— chọn cột —</option>
                {#each columnOptions as column (column.index)}
                  <option value={column.value}>{column.label}</option>
                {/each}
              </select>
            </div>
          {:else}
            <div class="field">
              <label for="map-amount">Cột Số tiền (bắt buộc)</label>
              <select id="map-amount" bind:value={mapAmount}>
                <option value="">— chọn cột —</option>
                {#each columnOptions as column (column.index)}
                  <option value={column.value}>{column.label}</option>
                {/each}
              </select>
            </div>
          {/if}
          <div class="field">
            <label for="map-desc">Cột Nội dung / diễn giải</label>
            <select id="map-desc" bind:value={mapDescription}>
              <option value="">— không có —</option>
              {#each columnOptions as column (column.index)}
                <option value={column.value}>{column.label}</option>
              {/each}
            </select>
          </div>
          <div class="field">
            <label for="map-balance">Cột Số dư</label>
            <select id="map-balance" bind:value={mapBalance}>
              <option value="">— không có —</option>
              {#each columnOptions as column (column.index)}
                <option value={column.value}>{column.label}</option>
              {/each}
            </select>
          </div>
          <div class="field">
            <label for="map-ref">Cột Mã giao dịch</label>
            <select id="map-ref" bind:value={mapReference}>
              <option value="">— không có —</option>
              {#each columnOptions as column (column.index)}
                <option value={column.value}>{column.label}</option>
              {/each}
            </select>
          </div>
          <div class="field">
            <label for="map-path">Nơi lưu profile TOML (bỏ trống = thư mục dữ liệu Flowly)</label>
            <div class="row-flex">
              <input
                id="map-path"
                bind:value={mapPath}
                placeholder="VD: D:\\xu\\profiles\\acb.toml"
              />
              <button class="btn secondary small" type="button" onclick={chooseMapPath}>
                Chọn…
              </button>
            </div>
          </div>
        </div>
        <div class="actions">
          <button class="btn" type="button" onclick={saveProfileAndPreview} disabled={mapBusy}>
            {mapBusy ? 'Đang lưu…' : 'Lưu profile & xem trước'}
          </button>
        </div>
        {#if mapSavedPath}
          <div class="sub">Đã lưu profile: <code>{mapSavedPath}</code></div>
        {/if}
      {/if}
    </details>
  </section>
{/if}

{#if preview}
  <section class="panel">
    <h2>Xem trước</h2>
    <div class="sub">
      {preview.rows.length} dòng đọc được, {preview.errors.length} lỗi, định dạng
      <strong>{preview.detectedEncoding}</strong>.
    </div>
    {#if preview.rows.length > 0}
      <table>
        <thead>
          <tr>
            <th>Dòng</th>
            <th>Ngày</th>
            <th>Diễn giải</th>
            <th>Cột gốc trong sao kê</th>
            <th class="num">Số tiền</th>
          </tr>
        </thead>
        <tbody>
          {#each preview.rows.slice(0, 10) as row (row.line)}
            <tr>
              <td class="muted">{row.line}</td>
              <td>{formatDate(row.occurredDate)}</td>
              <td>{row.description}</td>
              <td>
                <TxnDetails
                  details={{ kind: 'statement', fields: row.fields ?? [] }}
                  currency={currentCurrency}
                />
              </td>
              <td class="num" class:neg={row.amountMinor < 0} class:pos={row.amountMinor > 0}>
                {formatMoney(row.amountMinor, currentCurrency)}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    {#if preview.errors.length > 0}
      <div class="error-text">
        {#each preview.errors.slice(0, 10) as rowError (rowError.line)}
          <div>Dòng {rowError.line}: {rowError.message}</div>
        {/each}
      </div>
    {/if}
  </section>
{/if}

{#if report}
  <section class="panel">
    <h2>Kết quả nhập</h2>
    <div class="sub">
      Batch {report.batchId} — {report.inserted} mới, {report.skippedDuplicates} trùng bỏ qua,
      {report.failed} lỗi.
    </div>
    {#if report.rowErrors.length > 0}
      <div class="error-text">
        {#each report.rowErrors.slice(0, 10) as rowError (rowError.line)}
          <div>Dòng {rowError.line}: {rowError.message}</div>
        {/each}
      </div>
    {/if}
    <div class="actions">
      <a class="btn secondary" href="/pending">Xem chờ duyệt</a>
      <a class="btn secondary" href="/">Về tổng quan</a>
    </div>
  </section>
{/if}

<section class="panel">
  <div class="row-flex" style="justify-content:space-between">
    <div>
      <h2>Lịch sử đợt nhập</h2>
      <div class="sub">
        Mỗi lần nhập sao kê tạo một đợt. Hoàn tác sẽ xoá mềm các giao dịch còn sống của đợt
        đó (giao dịch vẫn còn trong backup), giúp bạn làm lại khi map cột hoặc chọn nhầm file.
      </div>
    </div>
    <button
      class="btn secondary small"
      type="button"
      onclick={loadBatches}
      disabled={busy || loading}
    >
      Tải lại
    </button>
  </div>

  {#if loading}
    <div class="empty">Đang tải lịch sử nhập…</div>
  {:else if batches.length === 0}
    <div class="empty">Chưa có đợt nhập sao kê nào.</div>
  {:else}
    <div class="table-scroll">
      <table class="batch-table">
        <thead>
          <tr>
            <th>Thời gian</th>
            <th>File / nguồn</th>
            <th>Tài khoản</th>
            <th class="num">Số dòng</th>
            <th class="num">Còn sống</th>
            <th>Trạng thái</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each batches as batch (batch.id)}
            <tr>
              <td class="muted nowrap">{formatImportedAt(batch.importedAt)}</td>
              <td>
                <strong>{batch.fileName || '(không có tên file)'}</strong>
                <div class="muted" style="font-size:11.5px">
                  {batch.source} · {batch.id.slice(0, 8)}…
                </div>
                {#if batch.error}
                  <div class="error-text" style="margin-top:2px">{batch.error}</div>
                {/if}
              </td>
              <td class="muted">{accountName(batch.accountId)}</td>
              <td class="num">{batch.rowCount}</td>
              <td class="num">{batch.liveCount}</td>
              <td>
                <span
                  class="badge"
                  class:confirmed={batch.status === 'completed'}
                  class:pending={batch.status !== 'completed'}
                >
                  {batchStatusLabel(batch.status)}
                </span>
              </td>
              <td>
                <button
                  class="btn danger small"
                  type="button"
                  onclick={() => undoBatch(batch)}
                  disabled={busy || batch.liveCount <= 0 || batch.status === 'undone'}
                >
                  Hoàn tác
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>

<section class="panel">
  <h2>Backup mã hoá</h2>
  <div class="sub">
    Backup dùng mật khẩu riêng, không phụ thuộc khoá SQLCipher. Mất mật khẩu = mất backup.
  </div>
  <div class="form-grid">
    <div class="field" style="grid-column:span 2">
      <label for="bk-path">Nơi lưu</label>
      <div class="row-flex">
        <input id="bk-path" bind:value={backupPath} placeholder="D:\\xu\\backup.xubk" />
        <button class="btn secondary small" onclick={chooseBackupPath} type="button">Chọn…</button>
      </div>
    </div>
    <div class="field">
      <label for="bk-pass">Mật khẩu backup (≥ 12 ký tự)</label>
      <input id="bk-pass" type="password" bind:value={backupPassword} autocomplete="new-password" />
    </div>
  </div>
  <div class="actions">
    <button class="btn" onclick={doBackup} disabled={busy}>Tạo backup</button>
  </div>
</section>

<style>
  .table-scroll {
    overflow-x: auto;
    margin-bottom: 0.5rem;
  }
  .batch-table {
    min-width: 760px;
  }
  .map-table {
    font-size: 0.82rem;
  }
  .map-table th,
  .map-table td {
    white-space: nowrap;
    padding: 0.35rem 0.5rem;
  }
  .map-table td {
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .map-table .picked-row td {
    background: var(--warn-soft);
  }
  details > summary {
    cursor: pointer;
    font-size: 0.95rem;
    padding: 0.15rem 0;
  }
  details[open] > summary {
    margin-bottom: 0.5rem;
  }
</style>
