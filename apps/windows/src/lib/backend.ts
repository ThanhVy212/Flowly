import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import { todayIso } from './format';
import * as demo from './mock';
import type {
  AccountDto,
  BackupInfoDto,
  BusinessReportDto,
  CategoryDto,
  CheckpointDriftDto,
  FlowPeriodKind,
  FxRateDto,
  ImportPreviewDto,
  ImportReportDto,
  OcrInstallProgressDto,
  OcrStatusDto,
  SaveProfileInput,
  StatementHeadDto,
  NotificationBatchItemDto,
  ParsedNotificationDto,
  ReceiptFieldsDto,
  SourceFlowReportDto,
  StatusDto,
  SummaryDto,
  TransactionDetails,
  TxnDto,
  WeeklyReportReminderDto,
  YearComparisonDto
} from './types';

export const isTauri =
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export class BackendUnavailable extends Error {
  constructor() {
    super(
      'Chế độ xem trước (trình duyệt): chỉ đọc dữ liệu demo. Thao tác ghi chỉ chạy trong app Tauri — mở bằng `npm run tauri dev` hoặc file .exe đã build.'
    );
    this.name = 'BackendUnavailable';
  }
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri) throw new BackendUnavailable();
  try {
    return await invoke<T>(cmd, args);
  } catch (error) {
    throw new Error(typeof error === 'string' ? error : String(error));
  }
}

export function monthRange(): { from: string; to: string } {
  const today = todayIso();
  return { from: `${today.slice(0, 7)}-01`, to: today };
}

export async function getStatus(): Promise<StatusDto> {
  if (!isTauri) return demo.demoStatus();
  return call<StatusDto>('status');
}

export async function getSummary(from: string, to: string): Promise<SummaryDto> {
  if (!isTauri) return demo.demoSummary(from, to);
  return call<SummaryDto>('summary', { from, to });
}

export async function listTransactions(limit = 50): Promise<TxnDto[]> {
  if (!isTauri) return demo.demoTransactions().slice(0, limit);
  return call<TxnDto[]>('list_transactions', { limit });
}

export async function listPending(limit = 200): Promise<TxnDto[]> {
  if (!isTauri) return demo.demoPending();
  return call<TxnDto[]>('list_pending', { limit });
}

export async function listUnclassified(limit = 200): Promise<TxnDto[]> {
  if (!isTauri) return demo.demoUnclassified();
  return call<TxnDto[]>('list_unclassified', { limit });
}

export async function listAccounts(): Promise<AccountDto[]> {
  if (!isTauri) return demo.demoAccounts();
  return call<AccountDto[]>('list_accounts');
}

export async function listCategories(): Promise<CategoryDto[]> {
  if (!isTauri) return demo.demoCategories();
  return call<CategoryDto[]>('list_categories');
}

export async function addAccount(input: {
  name: string;
  accountType: string;
  currency: string;
  openingBalance: string;
  institution?: string;
  last4?: string;
}): Promise<AccountDto> {
  return call<AccountDto>('add_account', input);
}

export async function listCheckpoints(): Promise<CheckpointDriftDto[]> {
  if (!isTauri) return demo.demoCheckpoints();
  return call<CheckpointDriftDto[]>('checkpoints');
}

export async function addCheckpoint(input: {
  accountId: string;
  balance: string;
  date?: string;
}): Promise<void> {
  return call<void>('add_checkpoint', input);
}

export async function addTransaction(input: {
  accountId: string;
  amount: string;
  date: string;
  note?: string;
  categoryId?: string;
  scope?: 'personal' | 'business' | '';
  businessParty?: string;
  invoiceNumber?: string;
  vat?: string;
  reimbursable?: boolean;
  confirm: boolean;
  currency?: string;
  fxRate?: string;
  details?: TransactionDetails;
}): Promise<TxnDto> {
  return call<TxnDto>('add_transaction', { ...input, reimbursable: input.reimbursable ?? false });
}

export async function latestFxRate(
  base: string,
  date?: string
): Promise<FxRateDto | null> {
  if (!isTauri) return demo.demoLatestFxRate(base);
  return call<FxRateDto | null>('latest_fx_rate', {
    base,
    quote: 'VND',
    date: date || null
  });
}

export async function confirmTransactions(ids: string[]): Promise<number> {
  return call<number>('confirm_transactions', { ids });
}

export async function deleteTransaction(id: string): Promise<void> {
  return call<void>('delete_transaction', { id });
}

export async function setTransactionCategory(
  id: string,
  categoryId: string
): Promise<void> {
  return call<void>('set_transaction_category', { id, categoryId });
}

export async function setTransactionScope(
  id: string,
  scope: 'personal' | 'business' | ''
): Promise<void> {
  return call<void>('set_transaction_scope', { id, scope });
}

export async function getScopeOverview(year: number): Promise<YearComparisonDto> {
  if (!isTauri) return demo.demoScopeOverview(year);
  return call<YearComparisonDto>('scope_overview', { year });
}

export async function getSourceFlow(
  period: FlowPeriodKind,
  anchor: string,
  history = 8
): Promise<SourceFlowReportDto> {
  if (!isTauri) return demo.demoSourceFlow(period, anchor, history);
  return call<SourceFlowReportDto>('source_flow', { period, anchor, history });
}

export async function getWeeklyReportReminder(today?: string): Promise<WeeklyReportReminderDto> {
  if (!isTauri) return demo.demoWeeklyReportReminder(today);
  return call<WeeklyReportReminderDto>('weekly_report_reminder', { today: today ?? null });
}

export async function ackWeeklyReport(today?: string): Promise<WeeklyReportReminderDto> {
  if (!isTauri) return demo.demoAckWeeklyReport(today);
  return call<WeeklyReportReminderDto>('ack_weekly_report', { today: today ?? null });
}

export async function getBusinessReport(month: string): Promise<BusinessReportDto> {
  if (!isTauri) return demo.demoBusinessReport(month);
  return call<BusinessReportDto>('business_report_for', { month });
}

export async function exportBusinessReport(input: {
  month: string;
  file: string;
  markReported: boolean;
}): Promise<BusinessReportDto> {
  return call<BusinessReportDto>('export_business_report', input);
}

export async function importPreview(input: {
  file: string;
  accountId: string;
  profilePath: string;
}): Promise<ImportPreviewDto> {
  return call<ImportPreviewDto>('import_preview', input);
}

export async function importStatement(input: {
  file: string;
  accountId: string;
  profilePath: string;
  confirm: boolean;
  categorize: boolean;
}): Promise<ImportReportDto> {
  return call<ImportReportDto>('import_statement', input);
}

export async function statementHead(input: {
  file: string;
  maxRows?: number;
  delimiter?: string;
}): Promise<StatementHeadDto> {
  return call<StatementHeadDto>('statement_head', input);
}

export async function saveStatementProfile(input: SaveProfileInput): Promise<string> {
  return call<string>('save_statement_profile', { input });
}

export async function createBackup(input: {
  file: string;
  password: string;
}): Promise<BackupInfoDto> {
  return call<BackupInfoDto>('create_backup', input);
}

export async function readReceipt(path: string): Promise<ReceiptFieldsDto> {
  return call<ReceiptFieldsDto>('read_receipt', { path });
}

/** Compress and store the receipt photo next to its saved transaction. */
export async function saveReceiptImage(input: {
  transactionId: string;
  sourcePath: string;
}): Promise<{ width: number; height: number; byteSize: number }> {
  return call<{ width: number; height: number; byteSize: number }>('save_receipt_image', input);
}

/** Data URL of the stored compressed receipt image, or null when none. */
export async function readReceiptImage(transactionId: string): Promise<string | null> {
  return call<string | null>('read_receipt_image', { transactionId });
}

export async function ocrStatus(): Promise<OcrStatusDto> {
  return call<OcrStatusDto>('ocr_status');
}

export async function installOcrAuto(
  onProgress?: (progress: OcrInstallProgressDto) => void
): Promise<OcrStatusDto> {
  let unlisten: (() => void) | null = null;
  if (onProgress) {
    unlisten = await listen<OcrInstallProgressDto>('ocr-install-progress', (event) => {
      onProgress(event.payload);
    });
  }
  try {
    return await call<OcrStatusDto>('install_ocr_pack_auto');
  } finally {
    unlisten?.();
  }
}

export async function removeOcrPack(): Promise<OcrStatusDto> {
  return call<OcrStatusDto>('remove_ocr_pack');
}

export async function parseNotification(text: string): Promise<ParsedNotificationDto> {
  return call<ParsedNotificationDto>('parse_notification', { text });
}

export async function parseNotifications(text: string): Promise<NotificationBatchItemDto[]> {
  return call<NotificationBatchItemDto[]>('parse_notifications', { text });
}

export async function pickFile(
  filters: { name: string; extensions: string[] }[]
): Promise<string | null> {
  if (!isTauri) throw new BackendUnavailable();
  const selected = await open({
    multiple: false,
    directory: false,
    filters
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickSavePath(
  defaultPath: string,
  filters: { name: string; extensions: string[] }[]
): Promise<string | null> {
  if (!isTauri) throw new BackendUnavailable();
  const selected = await save({ defaultPath, filters });
  return typeof selected === 'string' ? selected : null;
}
