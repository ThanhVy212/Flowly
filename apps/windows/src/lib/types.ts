export interface AccountDto {
  id: string;
  name: string;
  accountType: string;
  currency: string;
  openingMinor: number;
  balanceMinor: number;
  pendingCount: number;
}

export interface TxnDto {
  id: string;
  accountId: string;
  accountName: string;
  currency: string;
  amountMinor: number;
  occurredDate: string;
  note: string | null;
  status: string;
  category: string | null;
  flag: string | null;
}

export interface CategoryDto {
  id: string;
  name: string;
  kind: string;
  parentId: string | null;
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

export interface SummaryDto {
  accounts: AccountDto[];
  totals: TotalsDto[];
  cashflow: CashflowDto;
  top: TopCategoryDto[];
  pendingCount: number;
  from: string;
  to: string;
}

export interface PreviewRowDto {
  line: number;
  occurredDate: string;
  amountMinor: number;
  description: string;
}

export interface RowErrorDto {
  line: number;
  message: string;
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

export interface BackupInfoDto {
  createdAt: string;
  transactionCount: number;
  pendingCount: number;
  totalsMinor: [string, number][];
}
