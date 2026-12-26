export interface AccountDto {
  id: string;
  name: string;
  accountType: string;
  currency: string;
  openingMinor: number;
  balanceMinor: number;
  pendingCount: number;
}

export interface DriftPendingDto {
  id: string;
  occurredDate: string;
  note: string | null;
  amountMinor: number;
}

export interface StatementGapDto {
  fromDate: string;
  toDate: string;
  fromBalanceMinor: number;
  toBalanceMinor: number;
  missingMinor: number;
}

export interface CheckpointDriftDto {
  accountId: string;
  name: string;
  currency: string;
  asOf: string;
  checkpointMinor: number;
  computedMinor: number;
  deltaMinor: number;
  pendingRows: DriftPendingDto[];
  pendingSumMinor: number;
  gaps: StatementGapDto[];
}

export interface DetailItem {
  name: string;
  quantity?: string | null;
  unitPriceMinor?: number | null;
  amountMinor?: number | null;
  vatMinor?: number | null;
  /** Printed VAT rate of the line, e.g. "8%". */
  vatRate?: string | null;
  /** Saving from a struck-through list price, in minor units. */
  discountMinor?: number | null;
  raw?: string | null;
}

export interface DetailField {
  label: string;
  value: string;
}

/** Structured details saved with a transaction: receipt lines, notification
 * fields or original statement columns, plus the raw text they came from. */
export interface TransactionDetails {
  kind?: string | null;
  items?: DetailItem[];
  fields?: DetailField[];
  rawText?: string | null;
  source?: string | null;
}

export interface TxnDto {
  id: string;
  accountId: string;
  accountName: string;
  currency: string;
  amountMinor: number;
  baseAmountMinor: number;
  fxRateNum: number | null;
  fxRateDen: number | null;
  occurredDate: string;
  note: string | null;
  details?: TransactionDetails | null;
  status: string;
  category: string | null;
  scope: 'personal' | 'business' | null;
  businessParty: string | null;
  invoiceNumber: string | null;
  vatMinor: number | null;
  reimbursable: boolean;
  reportedAt: string | null;
  flag: string | null;
  /** True when a compressed receipt image is saved with the transaction. */
  hasReceiptImage?: boolean;
}

export interface CategoryDto {
  id: string;
  name: string;
  kind: string;
  parentId: string | null;
  scope: 'personal' | 'business' | null;
}

export interface StatusDto {
  dbPath: string;
  ledgerName: string;
  deviceId: string;
  cipher: string | null;
  schemaVersion: number;
  pendingCount: number;
  backupStale: boolean;
  lastBackupAt: string | null;
}

export interface TotalsDto {
  currency: string;
  balanceMinor: number;
}

export interface CashflowDto {
  currency: string;
  incomeMinor: number;
  expenseMinor: number;
  netMinor: number;
  transactionCount: number;
}

export interface TopCategoryDto {
  name: string;
  totalMinor: number;
  transactionCount: number;
}

export interface ScopeSplitDto {
  currency: string;
  personalIncomeMinor: number;
  personalExpenseMinor: number;
  businessIncomeMinor: number;
  businessExpenseMinor: number;
  unclassifiedExpenseMinor: number;
}

export interface MonthlyScopePointDto {
  month: string;
  personalExpenseMinor: number;
  businessExpenseMinor: number;
  unclassifiedExpenseMinor: number;
  incomeMinor: number;
}

export interface YearComparisonDto {
  year: number;
  currency: string;
  current: MonthlyScopePointDto[];
  previous: MonthlyScopePointDto[];
  currentPersonalMinor: number;
  previousPersonalMinor: number;
  currentBusinessMinor: number;
  previousBusinessMinor: number;
}

export interface BusinessRowDto {
  id: string;
  occurredDate: string;
  note: string | null;
  details?: TransactionDetails | null;
  categoryName: string | null;
  accountName: string;
  businessParty: string | null;
  invoiceNumber: string | null;
  vatMinor: number;
  vatBaseMinor: number;
  currency: string;
  amountMinor: number;
  baseAmountMinor: number;
  fxRateNum: number | null;
  fxRateDen: number | null;
  reimbursable: boolean;
  reportedAt: string | null;
  hasReceiptImage?: boolean;
}

export interface FxRateDto {
  rateNum: number;
  rateDen: number;
}

export interface BusinessReportDto {
  month: string;
  currency: string;
  from: string;
  to: string;
  rows: BusinessRowDto[];
  rowCount: number;
  totalMinor: number;
  vatMinor: number;
  reimbursableMinor: number;
  reportedCount: number;
}

export type FlowPeriodKind = 'week' | 'month';

export interface SourceAccountFlowDto {
  accountId: string;
  name: string;
  accountType: string;
  currency: string;
  openingMinor: number;
  inflowMinor: number;
  outflowMinor: number;
  netMinor: number;
  closingMinor: number;
  inflowBaseMinor: number;
  outflowBaseMinor: number;
  netBaseMinor: number;
  transactionCount: number;
}

export interface IncomeSourceDto {
  categoryId: string | null;
  name: string;
  totalMinor: number;
  transactionCount: number;
}

export interface SourceFlowPointDto {
  key: string;
  label: string;
  from: string;
  to: string;
  inflowMinor: number;
  outflowMinor: number;
  netMinor: number;
  transactionCount: number;
}

export interface SourceFlowTransactionDto {
  id: string;
  occurredDate: string;
  note: string | null;
  categoryName: string | null;
  accountName: string;
  currency: string;
  /** Signed original-currency amount (negative = money out). */
  amountMinor: number;
  /** Signed VND value used by report totals. */
  baseAmountMinor: number;
  fxRateNum: number | null;
  fxRateDen: number | null;
  vatMinor: number | null;
  businessParty: string | null;
  invoiceNumber: string | null;
  scope: 'personal' | 'business' | null;
  details: TransactionDetails | null;
  hasReceiptImage: boolean;
}

export interface SourceFlowReportDto {
  kind: FlowPeriodKind;
  key: string;
  label: string;
  from: string;
  to: string;
  currency: string;
  inflowMinor: number;
  outflowMinor: number;
  netMinor: number;
  transactionCount: number;
  accounts: SourceAccountFlowDto[];
  incomeSources: IncomeSourceDto[];
  transactions: SourceFlowTransactionDto[];
  history: SourceFlowPointDto[];
}

export interface WeeklyReportReminderDto {
  weekKey: string;
  weekLabel: string;
  weekFrom: string;
  weekTo: string;
  reportDate: string;
  today: string;
  isSaturday: boolean;
  pending: boolean;
  acknowledged: boolean;
  currency: string;
  inflowMinor: number;
  outflowMinor: number;
  netMinor: number;
  transactionCount: number;
}

export interface SummaryDto {
  accounts: AccountDto[];
  totals: TotalsDto[];
  cashflow: CashflowDto;
  top: TopCategoryDto[];
  split: ScopeSplitDto;
  pendingCount: number;
  from: string;
  to: string;
}

export interface PreviewRowDto {
  line: number;
  occurredDate: string;
  amountMinor: number;
  description: string;
  fields?: DetailField[];
}

export interface RowErrorDto {
  line: number;
  message: string;
}

export interface StatementHeadDto {
  format: string;
  delimiter: string | null;
  rows: string[][];
}

export type AmountConvention = 'signed' | 'debit_credit' | 'absolute_debit';

export interface SaveProfileInput {
  path: string;
  bank: string;
  delimiter: string | null;
  skipRows: number;
  amountConvention: AmountConvention;
  date: string;
  description: string | null;
  amount: string | null;
  debit: string | null;
  credit: string | null;
  balance: string | null;
  reference: string | null;
}

export interface ImportPreviewDto {
  rows: PreviewRowDto[];
  errors: RowErrorDto[];
  detectedEncoding: string;
}

export interface ImportReportDto {
  batchId: string;
  inserted: number;
  skippedDuplicates: number;
  failed: number;
  detectedEncoding: string;
  rowErrors: RowErrorDto[];
}

export interface ReceiptItemDto {
  name: string;
  quantity: string | null;
  unitPriceMinor: number | null;
  amountMinor: number | null;
  vatMinor: number | null;
  vatRate: string | null;
  discountMinor: number | null;
  raw: string;
}

export interface ReceiptFieldsDto {
  seller: string | null;
  date: string | null;
  invoiceNumber: string | null;
  totalMinor: number | null;
  vatMinor: number | null;
  discountMinor: number | null;
  roundingMinor: number | null;
  items: ReceiptItemDto[];
  currency: string;
  rawText: string;
  engineLanguage: string | null;
  warnings: string[];
}

export interface TesseractStatusDto {
  dir: string;
  exe: string;
  version: string;
  languages: string[];
  source: 'managed' | 'env' | 'system' | 'path' | string;
  hasVietnamese: boolean;
}

export interface InstalledOcrPackDto {
  name: string;
  version: string | null;
  catalogId: string | null;
  license: string | null;
  source: string | null;
}

export interface OcrInstallInfoDto {
  packageName: string;
  version: string;
  license: string;
  source: string;
  sourceUrl: string;
  approxDownloadBytes: number;
  languages: string[];
}

export interface OcrInstallProgressDto {
  stage: string;
  message: string;
  downloadedBytes: number;
  totalBytes: number;
}

export interface OcrStatusDto {
  windowsLanguages: string[];
  tesseract: TesseractStatusDto | null;
  active: 'tesseract' | 'windows' | string;
  activeLanguage: string | null;
  packDir: string | null;
  packManaged: boolean;
  installedPack: InstalledOcrPackDto | null;
  installInfo: OcrInstallInfoDto;
}

export interface ParsedNotificationDto {
  amountMinor: number;
  occurredDate: string | null;
  last4: string | null;
  note: string;
  balanceAfterMinor: number | null;
  direction: 'in' | 'out';
  /** Full original pasted message (never truncated). */
  rawText: string;
  warnings: string[];
}

export interface NotificationBatchItemDto {
  line: number;
  raw: string;
  parsed: ParsedNotificationDto | null;
  error: string | null;
}

export interface BackupInfoDto {
  createdAt: string;
  transactionCount: number;
  pendingCount: number;
  totalsMinor: [string, number][];
}
