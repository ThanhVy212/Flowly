<script lang="ts">
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import {
    addTransaction,
    deleteTransaction,
    getTransaction,
    isTauri,
    latestFxRate,
    listAccounts,
    listCategories,
    listTransactions,
    parseNotifications,
    pickFile,
    readReceipt,
    saveReceiptImage
  } from '$lib/backend';
  import { duplicateDraft } from '$lib/txn-prefill';
  import DateField from '$lib/DateField.svelte';
  import TxnDetails from '$lib/TxnDetails.svelte';
  import {
    convertToVnd,
    currencyExponent,
    formatDate,
    formatDual,
    formatMoney,
    fxRateToInput,
    parseAmountMinor,
    parseFxRate,
    todayIso
  } from '$lib/format';
  import { app, message } from '$lib/state.svelte';
  import type {
    AccountDto,
    CategoryDto,
    DetailField,
    NotificationBatchItemDto,
    ParsedNotificationDto,
    ReceiptFieldsDto,
    TransactionDetails,
    TxnDto
  } from '$lib/types';

  type ScopeValue = '' | 'personal' | 'business';

  /** Recent-history window for duplicate checks / suggestions (not 200). */
  const HISTORY_LIMIT = 100_000;

  let accounts = $state<AccountDto[]>([]);
  let categories = $state<CategoryDto[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let saving = $state(false);

  let accountId = $state('');
  let txnCurrency = $state('VND');
  let fxRate = $state('');
  let ratePrefillNote = $state<string | null>(null);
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
  let dropActive = $state(false);
  let dropZoneEl = $state<HTMLButtonElement | null>(null);
  let ocrWarnings = $state<string[]>([]);
  let ocrText = $state<string | null>(null);
  let ocrLanguage = $state<string | null>(null);
  /** Structured content of the scanned receipt / pasted notification that will
   * be saved with the next transaction (kept even if the user edits fields). */
  let attachedDetails = $state<TransactionDetails | null>(null);
  let attachedCurrency = $state('VND');
  /** Source image of the scanned receipt, compressed and stored when the
   * transaction is saved (null for pasted notifications/manual input). */
  let attachedImagePath = $state<string | null>(null);
  let pasteText = $state('');
  let pasteBusy = $state(false);
  let pasteWarnings = $state<string[]>([]);
  let batchItems = $state<NotificationBatchItemDto[]>([]);
  let batchSelected = $state<boolean[]>([]);
  let batchDuplicates = $state<number[]>([]);
  let batchBusy = $state(false);
  let batchNotice = $state<string | null>(null);
  let duplicateHint = $state<string | null>(null);
  let duplicateSignature = $state('');
  let categorySuggestion = $state<{ id: string; name: string } | null>(null);
  let lastSaved = $state<{ id: string; label: string; snapshot: FormSnapshot } | null>(null);
  let undoBusy = $state(false);
  /** Set when the form was prefilled from an existing transaction ("Nhân bản"). */
  let prefillSourceId = $state<string | null>(null);
  let prefillLabel = $state<string | null>(null);

  type FormSnapshot = {
    accountId: string;
    txnCurrency: string;
    fxRate: string;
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
    attachedDetails: TransactionDetails | null;
    attachedCurrency: string;
    attachedImagePath: string | null;
  };

  function allowedCurrencies(account?: AccountDto): string[] {
    const code = account?.currency ?? 'VND';
    return code === 'VND' ? ['VND', 'USD', 'CNY'] : [code];
  }

  let selectedAccount = $derived(accounts.find((account) => account.id === accountId));
  let currencyChoices = $derived(allowedCurrencies(selectedAccount));
  let needsFxRate = $derived(txnCurrency !== 'VND');
  let parsedRate = $derived(needsFxRate ? parseFxRate(fxRate) : null);
  let amountPreviewMinor = $derived(parseAmountMinor(amount, txnCurrency));
  let convertedPreviewMinor = $derived(
    needsFxRate && amountPreviewMinor !== null && parsedRate
      ? convertToVnd(amountPreviewMinor, txnCurrency, parsedRate)
      : null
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

  function clearDuplicateHint() {
    duplicateHint = null;
    duplicateSignature = '';
  }

  function clearOcrState() {
    ocrWarnings = [];
    ocrText = null;
    ocrLanguage = null;
  }

  async function setCurrency(next: string) {
    if (!allowedCurrencies(selectedAccount).includes(next)) return;
    txnCurrency = next;
    clearDuplicateHint();
    ratePrefillNote = null;
    if (next === 'VND') {
      fxRate = '';
      return;
    }
    fxRate = '';
    try {
      const rate = await latestFxRate(next, date);
      if (rate && txnCurrency === next && !fxRate) {
        fxRate = fxRateToInput({ num: rate.rateNum, den: rate.rateDen });
        ratePrefillNote = `Đã điền tỷ giá gần nhất cho 1 ${next} (có thể sửa).`;
      }
    } catch {
      // Prefill is best-effort; the user can still type the rate.
    }
  }

  function onAccountChange(event: Event) {
    const nextId = (event.currentTarget as HTMLSelectElement).value;
    accountId = nextId;
    clearOcrState();
    const account = accounts.find((item) => item.id === nextId);
    const code = account?.currency ?? 'VND';
    void setCurrency(code === 'VND' ? 'VND' : code);
  }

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

  function visibleCategoriesForScope(target: ScopeValue): CategoryDto[] {
    return categories.filter((category) => {
      if (target === 'business') {
        return category.scope === null || category.scope === 'business';
      }
      if (target === 'personal') {
        return category.scope === null || category.scope === 'personal';
      }
      return category.scope === null;
    });
  }

  async function applyPrefill(fromId: string) {
    let txn: TxnDto;
    try {
      txn = await getTransaction(fromId);
    } catch (err) {
      error = `Không điền sẵn được giao dịch nguồn: ${message(err)}`;
      return;
    }
    const sourceAccount = accounts.find((item) => item.id === txn.accountId);
    const account =
      sourceAccount && !sourceAccount.archived ? sourceAccount : selectedAccount;
    if (!account) return;
    accountId = account.id;
    const draft = duplicateDraft(txn, todayIso(), account.id, account.currency);
    txnCurrency = draft.currency;
    fxRate = draft.fxRate;
    ratePrefillNote =
      draft.currency !== 'VND' && draft.fxRate
        ? `Đã điền tỷ giá của giao dịch gốc cho 1 ${draft.currency} (có thể sửa).`
        : null;
    amount = draft.amount;
    date = draft.date;
    note = draft.note;
    scope = draft.scope;
    businessParty = draft.businessParty;
    invoiceNumber = draft.invoiceNumber;
    vat = draft.vat;
    reimbursable = draft.reimbursable;
    status = draft.status;
    attachedDetails = draft.details;
    attachedCurrency = draft.detailsCurrency;
    attachedImagePath = null;
    categoryId =
      draft.categoryId &&
      visibleCategoriesForScope(draft.scope).some((category) => category.id === draft.categoryId)
        ? draft.categoryId
        : '';
    prefillSourceId = draft.sourceId;
    prefillLabel = `${formatDual(txn.amountMinor, txn.currency, txn.baseAmountMinor)} ngày ${formatDate(txn.occurredDate)}${txn.note ? ` — ${txn.note}` : ''}`;
    clearDuplicateHint();
    clearOcrState();
    categorySuggestion = null;
    notice =
      'Đã điền sẵn từ giao dịch gốc — ngày mặc định là hôm nay, trạng thái chờ duyệt. Kiểm tra lại rồi bấm lưu. Ảnh hóa đơn gốc không được sao chép.';
  }

  async function load() {
    loading = true;
    error = null;
    try {
      [accounts, categories] = await Promise.all([listAccounts(), listCategories()]);
      if (!accountId && accounts.length > 0) {
        const remembered =
          typeof localStorage !== 'undefined' ? localStorage.getItem('xu-last-account') : null;
        accountId =
          remembered && accounts.some((account) => account.id === remembered)
            ? remembered
            : accounts[0].id;
        const account = accounts.find((item) => item.id === accountId);
        await setCurrency(account?.currency ?? 'VND');
      }
      const fromId = page.url.searchParams.get('from');
      if (fromId) await applyPrefill(fromId);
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
    if (amountPreviewMinor === null) {
      error = `Không đọc được số tiền: ${amount}`;
      return;
    }
    if (amountPreviewMinor === 0) {
      error = 'Số tiền phải khác 0.';
      return;
    }
    if (txnCurrency !== 'VND') {
      if (!fxRate.trim()) {
        error = `Nhập tỷ giá VND cho 1 ${txnCurrency} (ví dụ 25400).`;
        return;
      }
      if (!parseFxRate(fxRate)) {
        error = 'Tỷ giá không hợp lệ — ví dụ 25400 hoặc 25400,5.';
        return;
      }
    }
    if (scope === 'business' && vat.trim() && parseAmountMinor(vat, txnCurrency) === null) {
      error = `Không đọc được VAT (${txnCurrency}): ${vat}`;
      return;
    }
    saving = true;
    try {
      // Soft duplicate check (same account, same currency and signed amount,
      // date ±1 day, same note or one missing). Warns once; pressing save again proceeds.
      const signature = [
        accountId,
        txnCurrency,
        amount.trim(),
        date,
        note.trim().toLowerCase()
      ].join('|');
      if (duplicateSignature !== signature) {
        const amountMinor = parseAmountMinor(amount, txnCurrency);
        if (amountMinor !== null) {
          const recent = await listTransactions(HISTORY_LIMIT);
          const wantedNote = normalizeNote(note);
          const match = recent.find((item) => {
            // The transaction this form was duplicated from is expected to match.
            if (item.id === prefillSourceId) return false;
            if (
              item.accountId !== accountId ||
              item.currency !== txnCurrency ||
              item.amountMinor !== amountMinor
            )
              return false;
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
              `Có thể trùng giao dịch đã có: ${formatDual(match.amountMinor, match.currency, match.baseAmountMinor)}` +
              ` ngày ${formatDate(match.occurredDate)}` +
              `${match.note ? ` — ${match.note}` : ''} (${match.status === 'pending' ? 'chờ duyệt' : 'đã duyệt'}).`;
            duplicateSignature = signature;
            return;
          }
        }
      }
      const snapshot: FormSnapshot = {
        accountId,
        txnCurrency,
        fxRate,
        amount,
        date,
        note,
        categoryId,
        scope,
        businessParty,
        invoiceNumber,
        vat,
        reimbursable,
        status,
        attachedDetails,
        attachedCurrency,
        attachedImagePath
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
        confirm: status === 'confirmed',
        currency: txnCurrency,
        fxRate: txnCurrency === 'VND' ? undefined : fxRate.trim(),
        details: attachedDetails ?? undefined
      });
      const tags = [
        txn.status === 'pending' ? 'chờ duyệt' : 'đã duyệt',
        txn.scope === 'business' ? 'chi phí doanh nghiệp' : txn.scope === 'personal' ? 'cá nhân' : null
      ].filter(Boolean);
      let imageNote = '';
      if (attachedImagePath) {
        try {
          const image = await saveReceiptImage({
            transactionId: txn.id,
            sourcePath: attachedImagePath
          });
          imageNote = ` Đã lưu kèm ảnh hóa đơn (${Math.max(1, Math.round(image.byteSize / 1024))} KB).`;
        } catch (err) {
          imageNote = ` Chưa lưu được ảnh hóa đơn: ${message(err)}`;
        }
      }
      notice = `Đã lưu ${formatDual(txn.amountMinor, txn.currency, txn.baseAmountMinor)} — ${tags.join(', ')}.${imageNote}`;
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('xu-last-account', accountId);
      }
      await app.refreshStatus();
      lastSaved = {
        id: txn.id,
        label: `${formatDual(txn.amountMinor, txn.currency, txn.baseAmountMinor)} ngày ${formatDate(txn.occurredDate)}`,
        snapshot
      };
      duplicateHint = null;
      duplicateSignature = '';
      categorySuggestion = null;
      prefillSourceId = null;
      prefillLabel = null;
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
      attachedDetails = null;
      attachedCurrency = 'VND';
      attachedImagePath = null;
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
      await app.refreshStatus();
      const s = saved.snapshot;
      accountId = s.accountId;
      txnCurrency = s.txnCurrency;
      fxRate = s.fxRate;
      ratePrefillNote = null;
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
      attachedDetails = s.attachedDetails;
      attachedCurrency = s.attachedCurrency;
      attachedImagePath = s.attachedImagePath;
      lastSaved = null;
      clearDuplicateHint();
      clearOcrState();
      categorySuggestion = null;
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

  /** Same soft-duplicate rule as the single form: same account, same signed
   * amount, date ±1 day, and same note (or one side has no note). */
  function potentialDuplicate(
    recent: TxnDto[],
    accountId: string,
    currency: string,
    amountMinor: number,
    date: string,
    note: string
  ): TxnDto | undefined {
    const wantedNote = normalizeNote(note);
    return recent.find((item) => {
      if (
        item.accountId !== accountId ||
        item.currency !== currency ||
        item.amountMinor !== amountMinor
      )
        return false;
      const diff = Math.abs(
        new Date(`${date}T00:00:00Z`).getTime() - new Date(`${item.occurredDate}T00:00:00Z`).getTime()
      );
      if (Number.isNaN(diff) || diff > 86_400_000) return false;
      const existingNote = normalizeNote(item.note ?? '');
      return !existingNote || !wantedNote || existingNote === wantedNote;
    });
  }

  function batchWarnings(item: NotificationBatchItemDto): string[] {
    return (item.parsed?.warnings ?? []).filter((warning) => !warning.includes('chỉ là gợi ý'));
  }

  function currentAccountName(): string {
    return accounts.find((account) => account.id === accountId)?.name ?? 'tài khoản';
  }

  let batchSelectedCount = $derived(
    batchItems.reduce(
      (count, item, index) => count + (batchSelected[index] && item.parsed ? 1 : 0),
      0
    )
  );

  function applyCategorySuggestion() {
    if (!categorySuggestion) return;
    categoryId = categorySuggestion.id;
    categorySuggestion = null;
  }

  async function suggestCategory() {
    categorySuggestion = null;
    if (!isTauri || categoryId || note.trim().length < 3) return;
    try {
      const recent = await listTransactions(HISTORY_LIMIT);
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

  function detailFields(
    entries: Array<[string, string | null | undefined]>
  ): DetailField[] {
    const out: DetailField[] = [];
    for (const [label, value] of entries) {
      const text = value?.trim();
      if (text) out.push({ label, value: text });
    }
    return out;
  }

  /** Structured receipt content saved with the transaction: every expense line
   * plus seller/invoice/total fields and the full OCR text. */
  function receiptDetails(fields: ReceiptFieldsDto): TransactionDetails {
    const currency = fields.currency || 'VND';
    return {
      kind: 'receipt',
      items: (fields.items ?? []).map((item) => ({
        name: item.name,
        quantity: item.quantity,
        unitPriceMinor: item.unitPriceMinor,
        amountMinor: item.amountMinor,
        vatMinor: item.vatMinor,
        vatRate: item.vatRate,
        discountMinor: item.discountMinor,
        raw: item.raw
      })),
      fields: detailFields([
        ['Cửa hàng', fields.seller],
        ['Ngày', fields.date ? formatDate(fields.date) : null],
        ['Số hóa đơn', fields.invoiceNumber],
        ['Tổng tiền', fields.totalMinor !== null ? formatMoney(fields.totalMinor, currency) : null],
        ['VAT', fields.vatMinor !== null ? formatMoney(fields.vatMinor, currency) : null],
        [
          'Giảm giá / tiết kiệm',
          fields.discountMinor !== null ? formatMoney(fields.discountMinor, currency) : null
        ],
        [
          'Làm tròn',
          fields.roundingMinor !== null ? formatMoney(fields.roundingMinor, currency) : null
        ],
        ['Tiền tệ', currency]
      ]),
      rawText: fields.rawText,
      source: fields.engineLanguage ? `OCR ${fields.engineLanguage}` : 'OCR hóa đơn'
    };
  }

  /** Structured content of a pasted bank/wallet notification: parsed fields
   * plus the full original message (never only the parsed total). */
  function notificationDetails(parsed: ParsedNotificationDto): TransactionDetails {
    return {
      kind: 'notification',
      fields: detailFields([
        ['Số tiền', formatMoney(parsed.amountMinor, 'VND')],
        ['Ngày giao dịch', parsed.occurredDate ? formatDate(parsed.occurredDate) : null],
        ['Tài khoản', parsed.last4 ? `…${parsed.last4}` : null],
        ['Nội dung', parsed.note],
        [
          'Số dư sau giao dịch',
          parsed.balanceAfterMinor !== null ? formatMoney(parsed.balanceAfterMinor, 'VND') : null
        ],
        ['Loại', parsed.direction === 'out' ? 'Chi (ghi nợ)' : 'Thu (ghi có)']
      ]),
      rawText: parsed.rawText || '',
      source: 'Tin nhắn ngân hàng'
    };
  }

  const RECEIPT_EXTENSIONS = ['jpg', 'jpeg', 'png', 'webp'];

  function isReceiptImagePath(path: string): boolean {
    const name = path.split(/[\\/]/).pop() ?? '';
    const dot = name.lastIndexOf('.');
    if (dot < 0) return false;
    return RECEIPT_EXTENSIONS.includes(name.slice(dot + 1).toLowerCase());
  }

  /** Tauri reports drag positions in physical pixels relative to the webview;
   * the drop zone's rect is in CSS pixels, so scale by devicePixelRatio. */
  function isOverDropZone(position: { x: number; y: number }): boolean {
    const zone = dropZoneEl;
    if (!zone) return false;
    const scale = window.devicePixelRatio || 1;
    const x = position.x / scale;
    const y = position.y / scale;
    const rect = zone.getBoundingClientRect();
    return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
  }

  async function scanReceipt() {
    if (!isTauri) {
      error = 'Chế độ xem trước: đọc hóa đơn cần app Tauri.';
      return;
    }
    try {
      const file = await pickFile([
        { name: 'Ảnh hóa đơn', extensions: RECEIPT_EXTENSIONS }
      ]);
      if (file) await processReceipt(file);
    } catch (err) {
      error = message(err);
    }
  }

  async function processReceipt(file: string) {
    error = null;
    notice = null;
    if (!isTauri) {
      error = 'Chế độ xem trước: đọc hóa đơn cần app Tauri.';
      return;
    }
    if (ocrBusy) return;
    try {
      ocrBusy = true;
      clearOcrState();
      attachedDetails = null;
      attachedCurrency = 'VND';
      attachedImagePath = null;
      const fields = await readReceipt(file);
      attachedDetails = receiptDetails(fields);
      attachedCurrency = fields.currency || 'VND';
      attachedImagePath = file;
      if (fields.seller) {
        note = fields.seller;
        if (scope === 'business') businessParty = fields.seller;
      }
      if (fields.date) date = fields.date;
      const detected = fields.currency || 'VND';
      const account = accounts.find((item) => item.id === accountId);
      const allowed = allowedCurrencies(account);
      const warnings = [...fields.warnings];
      let unsupported = false;
      if (!allowed.includes(detected)) {
        unsupported = true;
        warnings.push(
          `Hóa đơn ghi ${detected} nhưng tài khoản ${account?.name ?? ''} dùng ${account?.currency ?? 'VND'} — không tự điền số tiền; hãy nhập tay hoặc chọn tài khoản VND.`
        );
      } else {
        await setCurrency(detected);
        if (fields.totalMinor !== null) amount = minorToInput(-fields.totalMinor, detected);
        if (fields.vatMinor !== null) vat = minorToInput(fields.vatMinor, detected);
        if (detected !== 'VND' && !fxRate.trim()) {
          warnings.push(`Chưa có tỷ giá gần nhất cho 1 ${detected}; nhập tỷ giá VND trước khi lưu.`);
        }
      }
      if (fields.invoiceNumber) invoiceNumber = fields.invoiceNumber;
      ocrWarnings = warnings;
      ocrText = fields.rawText;
      ocrLanguage = fields.engineLanguage;
      if (fields.totalMinor === null) {
        error = 'Không đọc được tổng tiền — nhập tay rồi đối chiếu văn bản OCR bên dưới.';
      } else if (unsupported) {
        notice = `Đã đọc ảnh nhưng hóa đơn ghi ${detected} không khớp tài khoản — chưa tự điền số tiền. Kiểm tra cảnh báo bên dưới.`;
      } else {
        notice = 'Đã đọc ảnh — kiểm tra lại số tiền, ngày và nội dung trước khi lưu.';
      }
    } catch (err) {
      clearOcrState();
      attachedDetails = null;
      attachedCurrency = 'VND';
      attachedImagePath = null;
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
    batchNotice = null;
    batchItems = [];
    batchSelected = [];
    batchDuplicates = [];
    pasteWarnings = [];
    attachedDetails = null;
    attachedCurrency = 'VND';
    attachedImagePath = null;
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
      const items = await parseNotifications(pasteText);
      if (items.length === 0) {
        error = 'Không thấy nội dung tin nhắn.';
        return;
      }
      if (items.length === 1) {
        // Single message: fill the form exactly like before.
        const only = items[0];
        if (!only.parsed) {
          error = only.error ?? 'Không đọc được tin nhắn.';
          return;
        }
        const parsed = only.parsed;
        amount = vnd(parsed.amountMinor);
        if (parsed.occurredDate) date = parsed.occurredDate;
        if (parsed.note) note = parsed.note;
        attachedDetails = notificationDetails(parsed);
        pasteWarnings = parsed.warnings;
        notice = 'Đã phân tích tin nhắn — kiểm tra lại số tiền, ngày và tài khoản trước khi lưu.';
        return;
      }
      // Several messages: preview table, nothing is saved yet.
      batchItems = items;
      batchSelected = items.map((item) => item.parsed !== null);
      const parsedCount = items.filter((item) => item.parsed).length;
      const rejectedCount = items.length - parsedCount;
      batchNotice =
        `Đã tách ${items.length} tin: ${parsedCount} phân tích được, ${rejectedCount} bỏ qua. ` +
        'Bỏ chọn dòng chưa đúng rồi bấm nhập — mọi giao dịch vào trạng thái chờ duyệt.';
    } catch (err) {
      error = message(err);
    } finally {
      pasteBusy = false;
    }
  }

  async function importBatch() {
    error = null;
    notice = null;
    batchDuplicates = [];
    if (!isTauri) {
      error = 'Chế độ xem trước: nhập giao dịch cần app Tauri.';
      return;
    }
    if (!accountId) {
      error = 'Chọn tài khoản nhận giao dịch.';
      return;
    }
    const account = accounts.find((item) => item.id === accountId);
    if ((account?.currency ?? 'VND') !== 'VND') {
      error = 'Tin nhắn ngân hàng hiện chỉ hỗ trợ tài khoản VND.';
      return;
    }
    const chosen = batchItems
      .map((item, index) => ({ item, index }))
      .filter(({ item, index }) => batchSelected[index] && item.parsed);
    if (chosen.length === 0) {
      error = 'Chọn ít nhất một tin nhắn đã phân tích.';
      return;
    }
    batchBusy = true;
    try {
      const recent = await listTransactions(HISTORY_LIMIT);
      const duplicateIndexes: number[] = [];
      const chosenSet = new Set(chosen.map(({ index }) => index));
      chosen.forEach(({ item, index }, position) => {
        const parsed = item.parsed!;
        const date = parsed.occurredDate ?? todayIso();
        const earlier = chosen.slice(0, position).map(({ item: other, index: otherIndex }) => ({
          id: String(otherIndex),
          accountId,
          accountName: '',
          currency: 'VND',
          amountMinor: other.parsed!.amountMinor,
          baseAmountMinor: other.parsed!.amountMinor,
          fxRateNum: null,
          fxRateDen: null,
          occurredDate: other.parsed!.occurredDate ?? todayIso(),
          note: other.parsed!.note || null,
          status: 'pending',
          category: null,
          scope: null,
          businessParty: null,
          invoiceNumber: null,
          vatMinor: null,
          reimbursable: false,
          reportedAt: null,
          flag: null
        })) as TxnDto[];
        if (
          potentialDuplicate(recent, accountId, 'VND', parsed.amountMinor, date, parsed.note) ||
          potentialDuplicate(earlier, accountId, 'VND', parsed.amountMinor, date, parsed.note)
        ) {
          duplicateIndexes.push(index);
        }
      });
      if (duplicateIndexes.length > 0) {
        batchDuplicates = duplicateIndexes;
        return;
      }
      let inserted = 0;
      const failed = new Map<number, string>();
      for (const { item, index } of chosen) {
        const parsed = item.parsed!;
        try {
          await addTransaction({
            accountId,
            amount: String(parsed.amountMinor),
            date: parsed.occurredDate ?? todayIso(),
            note: parsed.note || undefined,
            confirm: false,
            details: notificationDetails(parsed)
          });
          inserted += 1;
        } catch (err) {
          failed.set(index, message(err));
        }
      }
      // Keep only rows that failed (retry) or were not selected (so the user
      // sees what is left), drop the ones that were saved.
      const remainingItems: NotificationBatchItemDto[] = [];
      const remainingSelected: boolean[] = [];
      batchItems.forEach((item, index) => {
        if (chosenSet.has(index) && !failed.has(index)) return;
        remainingItems.push(item);
        remainingSelected.push(failed.has(index) || batchSelected[index]);
      });
      batchItems = remainingItems;
      batchSelected = remainingSelected;
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('xu-last-account', accountId);
      }
      if (inserted > 0) await app.refreshStatus();
      if (failed.size === 0) {
        batchNotice = null;
        batchItems = [];
        batchSelected = [];
        pasteText = '';
        notice = `Đã nhập ${inserted} giao dịch từ tin nhắn vào ${account?.name ?? 'tài khoản'} (chờ duyệt). Kiểm tra lại ở màn Chờ duyệt.`;
      } else {
        const firstError = failed.values().next().value ?? '';
        batchNotice = `Đã nhập ${inserted} giao dịch; ${failed.size} dòng chưa lưu được (còn lại trong bảng). ${firstError}`;
      }
    } catch (err) {
      error = message(err);
    } finally {
      batchBusy = false;
    }
  }

  onMount(() => {
    void load();
    if (!isTauri) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === 'leave') {
          dropActive = false;
          return;
        }
        const over = isOverDropZone(payload.position);
        if (payload.type === 'enter' || payload.type === 'over') {
          dropActive = over && !ocrBusy;
          return;
        }
        dropActive = false;
        if (!over || ocrBusy) return;
        const image = payload.paths.find(isReceiptImagePath);
        if (image) {
          void processReceipt(image);
        } else if (payload.paths.length > 0) {
          error = 'Chỉ nhận ảnh hóa đơn JPG, PNG hoặc WebP.';
        }
      })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {
        // Drag-and-drop is a shortcut; the click-to-pick fallback stays.
      });
    return () => {
      disposed = true;
      dropActive = false;
      unlisten?.();
    };
  });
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
    {#if prefillLabel}
      <div class="prefill-banner">
        <div>
          <strong>Đang nhân bản giao dịch:</strong>
          {prefillLabel}.
          <div class="hint-line">
            Ngày mặc định là hôm nay, trạng thái Chờ duyệt; ảnh hóa đơn gốc không được sao chép.
            Sửa các trường cần thiết rồi bấm Lưu giao dịch.
          </div>
        </div>
        <a href="/add" data-sveltekit-reload>Nhập mới từ đầu</a>
      </div>
    {/if}
    <details class="paste-box">
      <summary>Dán tin nhắn / thông báo ngân hàng</summary>
      <div class="field">
        <label for="paste">Nội dung tin nhắn (dán 1 tin hoặc nhiều tin — mỗi tin cách nhau dòng trống / mỗi dòng 1 tin)</label>
        <textarea
          id="paste"
          rows="4"
          bind:value={pasteText}
          oninput={() => {
            batchItems = [];
            batchSelected = [];
            batchDuplicates = [];
            batchNotice = null;
            pasteWarnings = [];
          }}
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

    {#if batchNotice}
      <div class="hint-line batch-notice">{batchNotice}</div>
    {/if}

    {#if batchItems.length > 0}
      <div class="batch-box">
        {#if batchDuplicates.length > 0}
          <div class="batch-dup-note warn-text">
            Có dòng có thể trùng giao dịch đã có (hoặc trùng nhau trong cùng lần dán) — bỏ
            chọn dòng tô vàng rồi bấm nhập lại.
          </div>
        {/if}
        <div class="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Lấy</th>
                <th>Dòng</th>
                <th>Ngày</th>
                <th class="num">Số tiền</th>
                <th>Nội dung</th>
                <th>Kiểm tra</th>
              </tr>
            </thead>
            <tbody>
              {#each batchItems as item, index (index)}
                <tr
                  class:batch-rejected={!item.parsed}
                  class:batch-duplicate={batchDuplicates.includes(index)}
                >
                  <td>
                    {#if item.parsed}
                      <input
                        type="checkbox"
                        checked={batchSelected[index] ?? false}
                        aria-label={`Chọn tin nhắn dòng ${item.line}`}
                        onchange={(event) => {
                          batchSelected[index] = (event.currentTarget as HTMLInputElement).checked;
                          batchDuplicates = batchDuplicates.filter((i) => i !== index);
                        }}
                      />
                    {:else}
                      —
                    {/if}
                  </td>
                  <td class="muted">{item.line}</td>
                  {#if item.parsed}
                    <td>
                      {#if item.parsed.occurredDate}
                        {formatDate(item.parsed.occurredDate)}
                      {:else}
                        <span class="warn-text">(hôm nay?)</span>
                      {/if}
                    </td>
                    <td
                      class="num"
                      class:neg={item.parsed.amountMinor < 0}
                      class:pos={item.parsed.amountMinor > 0}
                    >
                      {formatMoney(item.parsed.amountMinor, 'VND')}
                    </td>
                    <td>
                      {item.parsed.note || '—'}
                      {#if item.parsed.last4}
                        <span class="muted"> · …{item.parsed.last4}</span>
                      {/if}
                    </td>
                    <td class="check-cell">
                      {#if batchDuplicates.includes(index)}
                        <div class="warn-text">
                          Có thể trùng giao dịch đã có / tin khác trong cùng lần dán — bỏ chọn dòng này.
                        </div>
                      {/if}
                      {#each batchWarnings(item) as warning}
                        <div class="warn-text">{warning}</div>
                      {/each}
                    </td>
                  {:else}
                    <td colspan="4">
                      <div class="warn-text">Bỏ qua: {item.error}</div>
                      <div class="muted">“{item.raw}”</div>
                    </td>
                  {/if}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <div class="actions">
          <button
            class="btn"
            type="button"
            onclick={importBatch}
            disabled={batchBusy || batchSelectedCount === 0}
          >
            {batchBusy
              ? 'Đang nhập…'
              : `Nhập ${batchSelectedCount} giao dịch vào ${currentAccountName()} (chờ duyệt)`}
          </button>
        </div>
      </div>
    {/if}

    <form onsubmit={submit}>
      <div class="form-grid">
        <div class="field">
          <label for="account">Tài khoản</label>
          <select id="account" bind:value={accountId} onchange={onAccountChange}>
            {#each accounts as account (account.id)}
              <option value={account.id}>{account.name} ({account.currency})</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="txn-currency">Tiền tệ giao dịch</label>
          <select
            id="txn-currency"
            value={txnCurrency}
            onchange={(event) => {
              clearOcrState();
              void setCurrency((event.currentTarget as HTMLSelectElement).value);
            }}
            disabled={currencyChoices.length <= 1}
          >
            {#each currencyChoices as code (code)}
              <option value={code}>{code}</option>
            {/each}
          </select>
          {#if selectedAccount && selectedAccount.currency === 'VND' && currencyChoices.length > 1}
            <div class="hint-line">Thẻ Visa VND thanh toán ngoại tệ: chọn USD hoặc CNY.</div>
          {/if}
        </div>
        <div class="field">
          <label for="amount">Số tiền{needsFxRate ? ` (${txnCurrency})` : ''}</label>
          <input
            id="amount"
            bind:value={amount}
            inputmode="decimal"
            placeholder={needsFxRate ? '-12.50' : '-45.000'}
            autocomplete="off"
            aria-label="Số tiền"
            oninput={() => {
              clearDuplicateHint();
              clearOcrState();
            }}
          />
        </div>
        {#if needsFxRate}
          <div class="field">
            <label for="fx-rate">Tỷ giá (VND cho 1 {txnCurrency})</label>
            <input
              id="fx-rate"
              bind:value={fxRate}
              inputmode="decimal"
              placeholder="25400"
              autocomplete="off"
              aria-label={`Tỷ giá VND cho 1 ${txnCurrency}`}
              oninput={() => {
                ratePrefillNote = null;
                clearOcrState();
              }}
            />
            {#if ratePrefillNote}
              <div class="hint-line">{ratePrefillNote}</div>
            {/if}
            {#if parsedRate && amountPreviewMinor !== null && convertedPreviewMinor !== null}
              <div class="hint-line">
                Quy đổi: <strong>{formatMoney(convertedPreviewMinor, 'VND')}</strong>
              </div>
            {:else if fxRate.trim() && !parsedRate}
              <div class="hint-line warn-text">
                Tỷ giá không hợp lệ — ví dụ 25400 hoặc 25400,5.
              </div>
            {/if}
          </div>
        {/if}
        <div class="field">
          <label for="date">Ngày</label>
          <DateField
            id="date"
            bind:value={date}
            onchange={() => {
              clearDuplicateHint();
              clearOcrState();
              ratePrefillNote = null;
            }}
          />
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
            <label for="vat">VAT đã gồm trong số tiền{needsFxRate ? ` (${txnCurrency})` : ''}</label>
            <input
              id="vat"
              bind:value={vat}
              inputmode="decimal"
              placeholder={needsFxRate ? '1.00' : '181.818'}
              aria-label="VAT"
              oninput={clearOcrState}
            />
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
            oninput={() => {
              categorySuggestion = null;
              clearDuplicateHint();
              clearOcrState();
            }}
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

      <button
        class="drop-zone"
        class:drop-active={dropActive}
        type="button"
        onclick={scanReceipt}
        disabled={ocrBusy || saving}
        bind:this={dropZoneEl}
        aria-label="Kéo thả ảnh hóa đơn vào đây hoặc bấm để chọn ảnh"
      >
        <svg viewBox="0 0 24 24" width="26" height="26" aria-hidden="true">
          <path
            d="M12 16V4m0 0L7.5 8.5M12 4l4.5 4.5M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        <span class="drop-title">
          {ocrBusy
            ? 'Đang đọc hóa đơn…'
            : dropActive
              ? 'Thả ảnh hóa đơn để đọc'
              : 'Kéo thả ảnh hóa đơn vào đây'}
        </span>
        <span class="drop-sub">
          Hoặc bấm để chọn ảnh · JPG, PNG, WebP · Hóa đơn điện tử, hóa đơn bán lẻ
        </span>
      </button>

      <div class="actions">
        <button class="btn" type="submit" disabled={saving}>
          {saving ? 'Đang lưu…' : 'Lưu giao dịch'}
        </button>
        <a class="btn secondary" href="/pending">Xem chờ duyệt</a>
      </div>
    </form>

    {#if attachedDetails}
      <div class="attached-details">
        <div class="hint-line">
          {attachedDetails.kind === 'receipt'
            ? 'Nội dung hóa đơn sẽ lưu kèm giao dịch:'
            : 'Nội dung tin nhắn sẽ lưu kèm giao dịch:'}
          {#if attachedImagePath}
            <br />Ảnh hóa đơn sẽ được nén WebP (tối đa 1600 px, ≤ 300 KB) và lưu kèm để xem lại; ảnh gốc không bị sửa.
          {/if}
        </div>
        <TxnDetails
          details={attachedDetails}
          currency={attachedCurrency}
          open
          showRaw={false}
        />
      </div>
    {/if}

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
  .drop-zone {
    margin: 0.25rem 0 1rem;
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.3rem;
    padding: 1.1rem 1rem;
    border: 1.5px dashed var(--line-strong);
    border-radius: var(--radius);
    background: var(--panel-2);
    color: var(--muted);
    font: inherit;
    text-align: center;
    cursor: pointer;
    transition:
      border-color 120ms ease,
      background 120ms ease,
      color 120ms ease;
  }
  .drop-zone:hover:not(:disabled),
  .drop-zone:focus-visible {
    border-color: var(--brand);
    color: var(--ink);
    background: var(--brand-soft);
    outline: none;
  }
  .drop-zone.drop-active {
    border-color: var(--brand);
    border-style: solid;
    background: var(--brand-soft);
    color: var(--ink);
  }
  .drop-zone:disabled {
    cursor: default;
    opacity: 0.75;
  }
  .drop-zone svg {
    color: var(--brand-strong);
  }
  .drop-title {
    font-weight: 600;
    font-size: 0.95rem;
    color: var(--ink);
  }
  .drop-sub {
    font-size: 0.8rem;
    line-height: 1.4;
    color: var(--muted);
  }
  .prefill-banner {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin: 0.75rem 0 1rem;
    padding: 0.65rem 0.85rem;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--brand-soft);
    font-size: 0.88rem;
    line-height: 1.45;
  }
  .prefill-banner a {
    color: var(--brand-strong);
    font-size: 0.82rem;
    white-space: nowrap;
  }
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
  .batch-notice {
    margin: 0.75rem 0 0;
  }
  .batch-box {
    margin-top: 0.6rem;
    padding: 0.75rem;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--panel);
  }
  .batch-dup-note {
    margin-bottom: 0.5rem;
    font-weight: 600;
  }
  .batch-box .table-scroll {
    overflow-x: auto;
  }
  .batch-box table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.85rem;
  }
  .batch-box th,
  .batch-box td {
    padding: 0.4rem 0.5rem;
    border-bottom: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
  }
  .batch-box th {
    font-weight: 600;
    color: var(--muted);
    white-space: nowrap;
  }
  .batch-box td.num,
  .batch-box th.num {
    text-align: right;
    white-space: nowrap;
  }
  .batch-box .check-cell {
    min-width: 180px;
  }
  .batch-rejected td {
    background: var(--bg);
  }
  .batch-duplicate td {
    background: var(--warn-soft);
  }
  .warn-text {
    color: var(--ink);
    font-size: 0.8rem;
    line-height: 1.4;
  }
  .batch-box .actions {
    margin-top: 0.65rem;
    margin-bottom: 0;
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
  .attached-details {
    margin-top: 0.85rem;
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
