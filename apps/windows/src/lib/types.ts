export interface AccountDto {
  id: string;
  name: string;
  accountType: string;
  currency: string;
  openingMinor: number;
  openingDate: string;
  institution: string | null;
  last4: string | null;
  archived: boolean;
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
  categoryId?: string | null;
  scope: 'personal' | 'business' | null;
  businessParty: string | null;
  invoiceNumber: string | null;
  vatMinor: number | null;
  reimbursable: boolean;
  reportedAt: string | null;
  flag: string | null;
  transferGroupId?: string | null;
  /** True when a compressed receipt image is saved with the transaction. */
  hasReceiptImage?: boolean;
}

export interface CategoryDto {
  id: string;
  name: string;
  kind: string;
  parentId: string | null;
  scope: 'personal' | 'business' | null;
  sortOrder: number;
  isHidden: boolean;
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

export interface TxnPageDto {
  rows: TxnDto[];
  total: number;
}

export interface SearchTxnInput {
  text?: string;
  status?: '' | 'pending' | 'confirmed';
  accountId?: string;
  categoryId?: string;
  uncategorized?: boolean;
  scope?: '' | 'personal' | 'business';
  fromDate?: string;
  toDate?: string;
  hasImage?: boolean;
  merged?: boolean;
  trashed?: boolean;
  sort?: 'date' | 'amount';
  order?: 'asc' | 'desc';
  limit?: number;
  offset?: number;
}

export interface UpdateTxnInput {
  id: string;
  accountId?: string;
  amount: string;
  date: string;
  note?: string;
  categoryId?: string;
  scope?: '' | 'personal' | 'business';
  businessParty?: string;
  invoiceNumber?: string;
  vat?: string;
  reimbursable?: boolean;
  currency?: string;
  fxRate?: string;
  details?: TransactionDetails;
}

export interface TransferInput {
  fromAccountId: string;
  toAccountId: string;
  amount: string;
  toAmount?: string;
  date?: string;
  note?: string;
}

export interface UpdateAccountInput {
  id: string;
  name: string;
  accountType: string;
  openingBalance: string;
  openingDate?: string;
  institution?: string;
  last4?: string;
}

export interface BudgetCategoryUsageDto {
  categoryId: string | null;
  name: string;
  spentMinor: number;
  transactionCount: number;
}

export interface BudgetProgressDto {
  budgetId: string;
  categoryId: string | null;
  categoryName: string;
  startDate: string;
  month: string;
  limitMinor: number;
  spentMinor: number;
  remainingMinor: number;
  percent: number;
  overBudget: boolean;
  rollover: boolean;
  recurringForecastMinor: number;
  projectedMinor: number;
  byCategory: BudgetCategoryUsageDto[];
}

export interface SaveBudgetInput {
  id?: string;
  categoryId?: string;
  limit: string;
  startDate?: string;
  rollover?: boolean;
}

export interface RecurringDto {
  id: string;
  name: string;
  accountId: string;
  accountName: string;
  categoryId: string | null;
  categoryName: string | null;
  amountMinor: number;
  currency: string;
  rrule: string;
  nextDue: string;
  status: string;
  due: boolean;
}

export interface SaveRecurringInput {
  id?: string;
  name: string;
  accountId: string;
  categoryId?: string;
  amount: string;
  rrule: string;
  nextDue?: string;
}

export interface PostRecurringDto {
  created: number;
  rows: TxnDto[];
}

export interface ImportBatchDto {
  id: string;
  accountId: string | null;
  source: string;
  fileName: string | null;
  rowCount: number;
  status: string;
  error: string | null;
  importedAt: string;
  liveCount: number;
}

export interface RestoreResultDto {
  safetyBackup: string;
  rowsInserted: number;
  totalsMatch: boolean | null;
  manifest: BackupInfoDto;
}
