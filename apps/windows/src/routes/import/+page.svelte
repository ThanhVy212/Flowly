<script lang="ts">
  import { onMount } from 'svelte';
  import {
    createBackup,
    importPreview,
    importStatement,
    isTauri,
    listAccounts,
    pickFile,
    pickSavePath
  } from '$lib/backend';
  import { formatDate, formatMoney, todayIso } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type { AccountDto, ImportPreviewDto, ImportReportDto } from '$lib/types';

  let accounts = $state<AccountDto[]>([]);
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

  let backupPassword = $state('');
  let backupPath = $state('');

  const currentCurrency = $derived(
    accounts.find((account) => account.id === accountId)?.currency ?? 'VND'
  );

  async function load() {
    loading = true;
    try {
      accounts = await listAccounts();
      if (!accountId && accounts.length > 0) accountId = accounts[0].id;
    } catch (err) {
      error = message(err);
    } finally {
      loading = false;
    }
  }

  async function chooseCsv() {
    try {
      const file = await pickFile([
        { name: 'Sao kê CSV / Excel', extensions: ['csv', 'txt', 'xlsx', 'xls', 'xlsb', 'ods'] }
      ]);
      if (file) {
        csvPath = file;
        preview = null;
        report = null;
      }
    } catch (err) {
      error = message(err);
    }
  }

  async function chooseProfile() {
    try {
      const file = await pickFile([{ name: 'Profile TOML', extensions: ['toml'] }]);
      if (file) profilePath = file;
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
      error = 'Chọn profile TOML mô tả cột của sao kê.';
      return false;
    }
    return true;
  }

  async function doPreview() {
    if (!validate()) return;
    busy = true;
    report = null;
    try {
      preview = await importPreview({ file: csvPath, accountId, profilePath });
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function doImport() {
    if (!validate()) return;
    busy = true;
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
        <select id="imp-account" bind:value={accountId}>
          {#each accounts as account (account.id)}
            <option value={account.id}>{account.name} ({account.currency})</option>
          {/each}
        </select>
      </div>
      <div class="field">
        <label for="imp-csv">File sao kê</label>
        <div class="row-flex">
          <input id="imp-csv" bind:value={csvPath} placeholder="chọn file .csv / .xlsx" />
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

    <div class="actions">
      <button class="btn secondary" onclick={doPreview} disabled={busy}>Xem trước</button>
      <button class="btn" onclick={doImport} disabled={busy}>Nhập vào sổ</button>
    </div>
  {/if}
</section>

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
            <th class="num">Số tiền</th>
          </tr>
        </thead>
        <tbody>
          {#each preview.rows.slice(0, 10) as row (row.line)}
            <tr>
              <td class="muted">{row.line}</td>
              <td>{formatDate(row.occurredDate)}</td>
              <td>{row.description}</td>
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
