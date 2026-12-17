<script lang="ts">
  import { onMount } from 'svelte';
  import {
    addTransaction,
    deleteTransaction,
    isTauri,
    listAccounts,
    listCategories,
    listTransactions,
    parseNotification,
    pickFile,
    readReceipt
  } from '$lib/backend';
  import DateField from '$lib/DateField.svelte';
  import { formatDate, formatMoney, parseAmountMinor, todayIso } from '$lib/format';
  import { message } from '$lib/state.svelte';
  import type { AccountDto, CategoryDto } from '$lib/types';

  type ScopeValue = '' | 'personal' | 'business';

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
  let scope = $state<ScopeValue>('');
  let businessParty = $state('');
  let invoiceNumber = $state('');
  let vat = $state('');
  let reimbursable = $state(false);
  let status = $state<'pending' | 'confirmed'>('pending');
  let ocrBusy = $state(false);
  let ocrWarnings = $state<string[]>([]);
  let ocrText = $state<string | null>(null);
  let ocrLanguage = $state<string | null>(null);
  let pasteText = $state('');
  let pasteBusy = $state(false);
  let pasteWarnings = $state<string[]>([]);
  let duplicateHint = $state<string | null>(null);
  let duplicateSignature = $state('');
  let categorySuggestion = $state<{ id: string; name: string } | null>(null);
  let lastSaved = $state<{ id: string; label: string; snapshot: FormSnapshot } | null>(null);
  let undoBusy = $state(false);

  type FormSnapshot = {
    accountId: string;
    amount: string;
    date: string;
    note: string;
    categoryId: string;
    scope: ScopeValue;
    businessParty: string;
    invoiceNumber: string;
    vat: string;
    reimbursable: boolean;
    status: 'pending' | 'confirmed';
  };

  let visibleCategories = $derived(
    categories.filter((category) => {
      if (scope === 'business') {
        return category.scope === null || category.scope === 'business';
      }
      if (scope === 'personal') {
        return category.scope === null || category.scope === 'personal';
      }
      return category.scope === null;
    })
  );

  function pickScope(next: ScopeValue) {
    scope = next;
    categorySuggestion = null;
    if (categoryId && !visibleCategories.some((category) => category.id === categoryId)) {
      categoryId = '';
    }
    if (next !== 'business') {
      businessParty = '';
      invoiceNumber = '';
      vat = '';
      reimbursable = false;
    }
  }

  async function load() {
    loading = true;
    try {
      [accounts, categories] = await Promise.all([listAccounts(), listCategories()]);
      if (!accountId && accounts.length > 0) {
        const remembered =
          typeof localStorage !== 'undefined' ? localStorage.getItem('xu-last-account') : null;
        accountId =
          remembered && accounts.some((account) => account.id === remembered)
            ? remembered
            : accounts[0].id;
      }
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
      // Soft duplicate check (same account, same signed amount, date ±1 day,
      // same note or one missing). Warns once; pressing save again proceeds.
      const signature = [accountId, amount.trim(), date, note.trim().toLowerCase()].join('|');
      if (duplicateSignature !== signature) {
        const currency = accounts.find((account) => account.id === accountId)?.currency ?? 'VND';
        const amountMinor = parseAmountMinor(amount, currency);
        if (amountMinor !== null) {
          const recent = await listTransactions(200);
          const wantedNote = normalizeNote(note);
          const match = recent.find((item) => {
            if (item.accountId !== accountId || item.amountMinor !== amountMinor) return false;
            const diff = Math.abs(
              new Date(`${date}T00:00:00Z`).getTime() -
                new Date(`${item.occurredDate}T00:00:00Z`).getTime()
            );
            if (Number.isNaN(diff) || diff > 86_400_000) return false;
            const existingNote = normalizeNote(item.note ?? '');
            return !existingNote || !wantedNote || existingNote === wantedNote;
          });
          if (match) {
            duplicateHint =
              `Có thể trùng giao dịch đã có: ${formatMoney(match.amountMinor, match.currency)}` +
              ` ngày ${formatDate(match.occurredDate)}` +
              `${match.note ? ` — ${match.note}` : ''} (${match.status === 'pending' ? 'chờ duyệt' : 'đã duyệt'}).`;
            duplicateSignature = signature;
            return;
          }
        }
      }
      const snapshot: FormSnapshot = {
        accountId,
        amount,
        date,
        note,
        categoryId,
        scope,
        businessParty,
        invoiceNumber,
        vat,
        reimbursable,
        status
      };
      const txn = await addTransaction({
        accountId,
        amount: amount.trim(),
        date,
        note: note.trim() || undefined,
        categoryId: categoryId || undefined,
        scope,
        businessParty: scope === 'business' ? businessParty.trim() || undefined : undefined,
        invoiceNumber: scope === 'business' ? invoiceNumber.trim() || undefined : undefined,
        vat: scope === 'business' ? vat.trim() || undefined : undefined,
        reimbursable: scope === 'business' ? reimbursable : undefined,
        confirm: status === 'confirmed'
      });
      const tags = [
        txn.status === 'pending' ? 'chờ duyệt' : 'đã duyệt',
        txn.scope === 'business' ? 'chi phí doanh nghiệp' : txn.scope === 'personal' ? 'cá nhân' : null
      ].filter(Boolean);
      notice = `Đã lưu ${formatMoney(txn.amountMinor, txn.currency)} — ${tags.join(', ')}.`;
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('xu-last-account', accountId);
      }
      lastSaved = {
        id: txn.id,
        label: `${formatMoney(txn.amountMinor, txn.currency)} ngày ${formatDate(txn.occurredDate)}`,
        snapshot
      };
      duplicateHint = null;
      duplicateSignature = '';
      categorySuggestion = null;
      amount = '';
      note = '';
      categoryId = '';
      businessParty = '';
      invoiceNumber = '';
      vat = '';
      reimbursable = false;
      ocrWarnings = [];
      ocrText = null;
      ocrLanguage = null;
      pasteWarnings = [];
    } catch (err) {
      error = message(err);
    } finally {
      saving = false;
    }
  }

  async function undoLast() {
    if (!lastSaved || undoBusy) return;
    error = null;
    notice = null;
    undoBusy = true;
    try {
      const saved = lastSaved;
      await deleteTransaction(saved.id);
      const s = saved.snapshot;
      accountId = s.accountId;
      amount = s.amount;
      date = s.date;
      note = s.note;
      categoryId = s.categoryId;
      scope = s.scope;
      businessParty = s.businessParty;
      invoiceNumber = s.invoiceNumber;
      vat = s.vat;
      reimbursable = s.reimbursable;
      status = s.status;
      lastSaved = null;
      duplicateHint = null;
      duplicateSignature = '';
      notice = `Đã hoàn tác giao dịch ${saved.label} — form đã điền lại để sửa.`;
    } catch (err) {
      error = message(err);
    } finally {
      undoBusy = false;
    }
  }

  function normalizeNote(value: string): string {
    return value.trim().toLowerCase().replace(/\s+/g, ' ');
  }

  function applyCategorySuggestion() {
    if (!categorySuggestion) return;
    categoryId = categorySuggestion.id;
    categorySuggestion = null;
  }

  async function suggestCategory() {
    categorySuggestion = null;
    if (!isTauri || categoryId || note.trim().length < 3) return;
    try {
      const recent = await listTransactions(200);
      const key = normalizeNote(note);
      const hit = recent.find(
        (item) => item.category && normalizeNote(item.note ?? '') === key
      );
      if (!hit?.category) return;
      const category = visibleCategories.find((item) => item.name === hit.category);
      if (category) categorySuggestion = { id: category.id, name: category.name };
    } catch {
      // Suggestion is best-effort; ignore errors.
    }
  }

  async function scanReceipt() {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: đọc hóa đơn cần app Tauri.';
      return;
    }
    try {
      const file = await pickFile([
        { name: 'Ảnh hóa đơn', extensions: ['jpg', 'jpeg', 'png', 'webp'] }
      ]);
      if (!file) return;
      ocrBusy = true;
      const fields = await readReceipt(file);
      if (fields.seller) {
        note = fields.seller;
        if (scope === 'business') businessParty = fields.seller;
      }
      if (fields.date) date = fields.date;
      if (fields.totalMinor !== null) amount = vnd(-fields.totalMinor);
      if (fields.invoiceNumber) invoiceNumber = fields.invoiceNumber;
      if (fields.vatMinor !== null) vat = vnd(fields.vatMinor);
      ocrWarnings = fields.warnings;
      ocrText = fields.rawText;
      ocrLanguage = fields.engineLanguage;
      if (fields.totalMinor === null) {
        error = 'Không đọc được tổng tiền — nhập tay rồi đối chiếu văn bản OCR bên dưới.';
      } else {
        notice = 'Đã đọc ảnh — kiểm tra lại số tiền, ngày và nội dung trước khi lưu.';
      }
    } catch (err) {
      error = message(err);
    } finally {
      ocrBusy = false;
    }
  }

  function vnd(value: number): string {
    return value.toLocaleString('vi-VN', { maximumFractionDigits: 0 });
  }

  async function analyzeNotification() {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: phân tích tin nhắn cần app Tauri.';
      return;
    }
    if (!pasteText.trim()) {
      error = 'Dán tin nhắn/thông báo ngân hàng vào ô trước.';
      return;
    }
    pasteBusy = true;
    try {
      const parsed = await parseNotification(pasteText);
      amount = vnd(parsed.amountMinor);
      if (parsed.occurredDate) date = parsed.occurredDate;
      if (parsed.note) note = parsed.note;
      pasteWarnings = parsed.warnings;
      notice = 'Đã phân tích tin nhắn — kiểm tra lại số tiền, ngày và tài khoản trước khi lưu.';
    } catch (err) {
      pasteWarnings = [];
      error = message(err);
    } finally {
      pasteBusy = false;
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
    <details class="paste-box">
      <summary>Dán tin nhắn / thông báo ngân hàng</summary>
      <div class="field">
        <label for="paste">Nội dung tin nhắn</label>
        <textarea
          id="paste"
          rows="4"
          bind:value={pasteText}
          placeholder="MB Bank: TK 1234 vừa ghi nợ -45.000VND lúc 12/12/2026 08:30. ND: GRAB* RIDE. Số dư: 1.234.567VND"
          aria-label="Nội dung tin nhắn ngân hàng"
        ></textarea>
      </div>
      <div class="actions">
        <button
          class="btn secondary"
          type="button"
          onclick={analyzeNotification}
          disabled={pasteBusy || saving}
        >
          {pasteBusy ? 'Đang phân tích…' : 'Phân tích tin nhắn'}
        </button>
      </div>
    </details>

    {#if pasteWarnings.length > 0}
      <div class="ocr-warnings">
        {#each pasteWarnings as warning}
          <div>• {warning}</div>
        {/each}
      </div>
    {/if}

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
            aria-label="Số tiền"
          />
        </div>
        <div class="field">
          <label for="date">Ngày</label>
          <DateField id="date" bind:value={date} />
        </div>
        <div class="field">
          <label for="category">Danh mục (tuỳ chọn)</label>
          <select id="category" bind:value={categoryId}>
            <option value="">— Chưa phân loại —</option>
            {#each visibleCategories as category (category.id)}
              <option value={category.id}>{category.name}</option>
            {/each}
          </select>
        </div>
        <div class="field" style="grid-column:1 / -1">
          <span class="field-label" id="scope-label">Loại chi tiêu</span>
          <div class="scope-picker" role="group" aria-labelledby="scope-label">
            <button type="button" class:active={scope === ''} onclick={() => pickScope('')}>
              Chưa phân loại
            </button>
            <button
              type="button"
              class:active={scope === 'personal'}
              onclick={() => pickScope('personal')}
            >
              Cá nhân
            </button>
            <button
              type="button"
              class:active={scope === 'business'}
              onclick={() => pickScope('business')}
            >
              Doanh nghiệp
            </button>
          </div>
        </div>
        {#if scope === 'business'}
          <div class="field">
            <label for="party">Nhà cung cấp / nhân viên</label>
            <input
              id="party"
              bind:value={businessParty}
              placeholder="Công ty TNHH ABC / Nguyễn Văn Hùng"
              autocomplete="off"
              aria-label="Nhà cung cấp hoặc nhân viên"
            />
          </div>
          <div class="field">
            <label for="invoice">Số hóa đơn (tuỳ chọn)</label>
            <input id="invoice" bind:value={invoiceNumber} placeholder="HD-001" autocomplete="off" aria-label="Số hóa đơn" />
          </div>
          <div class="field">
            <label for="vat">VAT đã gồm trong số tiền</label>
            <input id="vat" bind:value={vat} inputmode="decimal" placeholder="181.818" aria-label="VAT" />
          </div>
          <div class="field checkbox">
            <input id="reimbursable" type="checkbox" bind:checked={reimbursable} />
            <label for="reimbursable">Cần hoàn ứng / xuất toán</label>
          </div>
        {/if}
        <div class="field" style="grid-column:1 / -1">
          <label for="note">Nội dung</label>
          <input
            id="note"
            bind:value={note}
            oninput={() => (categorySuggestion = null)}
            onblur={suggestCategory}
            placeholder="GRAB* RIDE"
            autocomplete="off"
            aria-label="Nội dung"
          />
          {#if categorySuggestion && !categoryId}
            <div class="hint-line">
              Gợi ý danh mục theo lịch sử:
              <button type="button" class="link-btn" onclick={applyCategorySuggestion}>
                {categorySuggestion.name}
              </button>
            </div>
          {/if}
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
        <button class="btn secondary" type="button" onclick={scanReceipt} disabled={ocrBusy || saving}>
          {ocrBusy ? 'Đang đọc ảnh…' : 'Đọc hóa đơn từ ảnh'}
        </button>
        <a class="btn secondary" href="/pending">Xem chờ duyệt</a>
      </div>
    </form>

    {#if duplicateHint}
      <div class="ocr-warnings">
        <div>• {duplicateHint}</div>
        <div>Bấm <strong>Lưu giao dịch</strong> lần nữa nếu vẫn muốn lưu.</div>
      </div>
    {/if}

    {#if ocrWarnings.length > 0}
      <div class="ocr-warnings">
        {#each ocrWarnings as warning}
          <div>• {warning}</div>
        {/each}
      </div>
    {/if}
    {#if ocrText}
      <details class="ocr-text">
        <summary>
          Văn bản OCR{ocrLanguage ? ` (${ocrLanguage})` : ''} — đối chiếu trước khi lưu
        </summary>
        <pre>{ocrText}</pre>
      </details>
    {/if}
  {/if}

  {#if error}<div class="error-text">{error}</div>{/if}
  {#if notice}<div class="success-text">{notice}</div>{/if}
  {#if lastSaved}
    <div class="undo-row">
      <span>Vừa lưu: {lastSaved.label}</span>
      <button class="btn secondary" type="button" onclick={undoLast} disabled={undoBusy}>
        {undoBusy ? 'Đang hoàn tác…' : 'Hoàn tác giao dịch vừa lưu'}
      </button>
    </div>
  {/if}
</section>

<style>
  .paste-box {
    margin: 0 0 1rem;
  }
  .paste-box summary {
    cursor: pointer;
    color: var(--muted);
    font-size: 0.9rem;
    padding: 0.4rem 0;
  }
  .paste-box textarea {
    font-family: inherit;
    font-size: 0.9rem;
    line-height: 1.5;
    resize: vertical;
  }
  .ocr-warnings {
    margin-top: 1rem;
    padding: 0.6rem 0.85rem;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--warn-soft);
    color: var(--ink);
    font-size: 0.85rem;
    line-height: 1.5;
  }
  .ocr-text {
    margin-top: 1rem;
    font-size: 0.85rem;
    color: var(--muted);
  }
  .ocr-text summary {
    cursor: pointer;
  }
  .ocr-text pre {
    margin: 0.5rem 0 0;
    padding: 0.75rem;
    max-height: 320px;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    color: var(--ink);
    font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
    font-size: 0.78rem;
    line-height: 1.45;
  }
  .hint-line {
    margin-top: 0.35rem;
    font-size: 0.82rem;
    color: var(--muted);
  }
  .link-btn {
    border: none;
    background: none;
    padding: 0;
    color: var(--brand-strong);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .undo-row {
    margin-top: 0.85rem;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem;
    font-size: 0.85rem;
    color: var(--muted);
  }
</style>
