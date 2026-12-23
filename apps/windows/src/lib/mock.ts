import { todayIso } from './format';
import type {
  AccountDto,
  BusinessReportDto,
  CategoryDto,
  CheckpointDriftDto,
  StatusDto,
  SummaryDto,
  TxnDto,
  YearComparisonDto
} from './types';

// Demo data used only when the SPA is opened in a normal browser (no Tauri).
// It lets the UI be reviewed without a Rust/WebView2 build.

const accounts: AccountDto[] = [
  {
    id: 'demo-mb',
    name: 'MB Bank',
    accountType: 'bank',
    currency: 'VND',
    openingMinor: 1_500_000,
    balanceMinor: 1_255_000,
    pendingCount: 1
  },
  {
    id: 'demo-momo',
    name: 'MoMo',
    accountType: 'ewallet',
    currency: 'VND',
    openingMinor: 0,
    balanceMinor: 200_000,
    pendingCount: 0
  }
];

const categories: CategoryDto[] = [
  { id: 'cat-food', name: 'Ăn uống', kind: 'expense', parentId: null, scope: null },
  { id: 'cat-market', name: 'Đi chợ', kind: 'expense', parentId: 'cat-food', scope: null },
  { id: 'cat-taxi', name: 'Grab/Taxi', kind: 'expense', parentId: null, scope: null },
  { id: 'cat-bill', name: 'Hoá đơn', kind: 'expense', parentId: null, scope: null },
  {
    id: 'cat-equipment',
    name: 'Thiết bị, dụng cụ',
    kind: 'expense',
    parentId: null,
    scope: 'business'
  },
  {
    id: 'cat-advance',
    name: 'Ứng lương nhân viên',
    kind: 'expense',
    parentId: null,
    scope: 'business'
  },
  { id: 'cat-salary', name: 'Lương', kind: 'income', parentId: null, scope: null }
];

const txns: TxnDto[] = [
  {
    id: 'demo-txn-1',
    accountId: 'demo-mb',
    accountName: 'MB Bank',
    currency: 'VND',
    amountMinor: -45_000,
    baseAmountMinor: -45_000,
    fxRateNum: null,
    fxRateDen: null,
    occurredDate: todayIso(),
    note: 'GRAB* RIDE',
    status: 'confirmed',
    category: 'Grab/Taxi',
    scope: 'personal',
    businessParty: null,
    invoiceNumber: null,
    vatMinor: null,
    reimbursable: false,
    reportedAt: null,
    flag: null
  },
  {
    id: 'demo-txn-2',
    accountId: 'demo-mb',
    accountName: 'MB Bank',
    currency: 'VND',
    amountMinor: -200_000,
    baseAmountMinor: -200_000,
    fxRateNum: null,
    fxRateDen: null,
    occurredDate: todayIso(),
    note: 'Chuyển đến MoMo',
    status: 'confirmed',
    category: null,
    scope: null,
    businessParty: null,
    invoiceNumber: null,
    vatMinor: null,
    reimbursable: false,
    reportedAt: null,
    flag: null
  },
  {
    id: 'demo-txn-3',
    accountId: 'demo-momo',
    accountName: 'MoMo',
    currency: 'VND',
    amountMinor: 200_000,
    baseAmountMinor: 200_000,
    fxRateNum: null,
    fxRateDen: null,
    occurredDate: todayIso(),
    note: 'Nhận từ MB Bank',
    status: 'confirmed',
    category: null,
    scope: null,
    businessParty: null,
    invoiceNumber: null,
    vatMinor: null,
    reimbursable: false,
    reportedAt: null,
    flag: null
  },
  {
    id: 'demo-txn-4',
    accountId: 'demo-mb',
    accountName: 'MB Bank',
    currency: 'VND',
    amountMinor: -89_000,
    baseAmountMinor: -89_000,
    fxRateNum: null,
    fxRateDen: null,
    occurredDate: todayIso(),
    note: 'WINMART THAO DIEN',
    status: 'pending',
    category: null,
    scope: null,
    businessParty: null,
    invoiceNumber: null,
    vatMinor: null,
    reimbursable: false,
    reportedAt: null,
    flag: null
  },
  {
    id: 'demo-txn-5',
    accountId: 'demo-mb',
    accountName: 'MB Bank (Visa)',
    currency: 'USD',
    amountMinor: -2_000,
    baseAmountMinor: -508_000,
    fxRateNum: 25_400,
    fxRateDen: 1,
    occurredDate: todayIso(),
    note: 'NETFLIX (USD)',
    status: 'confirmed',
    category: 'Hoá đơn',
    scope: 'personal',
    businessParty: null,
    invoiceNumber: null,
    vatMinor: null,
    reimbursable: false,
    reportedAt: null,
    flag: null
  }
];

const businessRows: BusinessReportDto['rows'] = [
  {
    id: 'demo-biz-1',
    occurredDate: `${todayIso().slice(0, 7)}-03`,
    note: 'Mua laptop cho nhân viên mới',
    categoryName: 'Thiết bị, dụng cụ',
    accountName: 'MB Bank',
    businessParty: 'Công ty TNHH ABC',
    invoiceNumber: 'HD-001',
    vatMinor: 1_636_364,
    vatBaseMinor: 1_636_364,
    currency: 'VND',
    amountMinor: -18_000_000,
    baseAmountMinor: -18_000_000,
    fxRateNum: null,
    fxRateDen: null,
    reimbursable: false,
    reportedAt: null
  },
  {
    id: 'demo-biz-2',
    occurredDate: `${todayIso().slice(0, 7)}-08`,
    note: 'Ứng lương tháng cho Hùng',
    categoryName: 'Ứng lương nhân viên',
    accountName: 'MB Bank',
    businessParty: 'Nguyễn Văn Hùng',
    invoiceNumber: null,
    vatMinor: 0,
    vatBaseMinor: 0,
    currency: 'VND',
    amountMinor: -2_000_000,
    baseAmountMinor: -2_000_000,
    fxRateNum: null,
    fxRateDen: null,
    reimbursable: true,
    reportedAt: null
  },
  {
    id: 'demo-biz-3',
    occurredDate: `${todayIso().slice(0, 7)}-10`,
    note: 'Hóa đơn AWS tháng này',
    categoryName: 'Thiết bị, dụng cụ',
    accountName: 'MB Bank (Visa)',
    businessParty: 'Amazon Web Services',
    invoiceNumber: 'INV-2026-09',
    vatMinor: 1_000,
    vatBaseMinor: 254_000,
    currency: 'USD',
    amountMinor: -12_000,
    baseAmountMinor: -3_048_000,
    fxRateNum: 25_400,
    fxRateDen: 1,
    reimbursable: true,
    reportedAt: null
  }
];

const yearPoints = [
  { month: '01', personal: 5_200_000, business: 1_500_000, income: 18_000_000 },
  { month: '02', personal: 6_100_000, business: 800_000, income: 18_000_000 },
  { month: '03', personal: 4_400_000, business: 20_000_000, income: 18_500_000 },
  { month: '04', personal: 5_900_000, business: 1_200_000, income: 18_000_000 },
  { month: '05', personal: 6_400_000, business: 0, income: 18_000_000 },
  { month: '06', personal: 4_800_000, business: 2_400_000, income: 19_000_000 }
];

function monthPoints(year: number): YearComparisonDto['current'] {
  return yearPoints.map((point) => ({
    month: `${year}-${point.month}`,
    personalExpenseMinor: point.personal,
    businessExpenseMinor: point.business,
    unclassifiedExpenseMinor: 350_000,
    incomeMinor: point.income
  }));
}

export function demoStatus(): StatusDto {
  return {
    dbPath: 'C:\\Users\\you\\AppData\\Roaming\\xu\\xu.db',
    ledgerName: 'Cá nhân',
    deviceId: 'demo-device',
    cipher: '4.21.0 community',
    schemaVersion: 3,
    pendingCount: 1,
    backupStale: true,
    lastBackupAt: null
  };
}

export function demoCheckpoints(): CheckpointDriftDto[] {
  return [
    {
      accountId: 'demo-mb',
      name: 'MB Bank',
      currency: 'VND',
      asOf: todayIso(),
      checkpointMinor: 1_255_000,
      computedMinor: 1_255_000,
      deltaMinor: 0,
      pendingRows: [],
      pendingSumMinor: 0,
      gaps: []
    },
    {
      accountId: 'demo-momo',
      name: 'MoMo',
      currency: 'VND',
      asOf: todayIso(),
      checkpointMinor: 150_000,
      computedMinor: 200_000,
      deltaMinor: 50_000,
      pendingRows: [
        {
          id: 'demo-pending-momo',
          occurredDate: todayIso(),
          note: 'Cà phê chờ duyệt',
          amountMinor: -50_000
        }
      ],
      pendingSumMinor: -50_000,
      gaps: []
    }
  ];
}

export function demoSummary(from: string, to: string): SummaryDto {
  return {
    accounts,
    totals: [{ currency: 'VND', balanceMinor: 1_455_000 }],
    cashflow: {
      currency: 'VND',
      incomeMinor: 0,
      expenseMinor: 245_000,
      netMinor: -245_000,
      transactionCount: 3
    },
    top: [
      { name: 'Đi chợ', totalMinor: 89_000, transactionCount: 1 },
      { name: 'Grab/Taxi', totalMinor: 45_000, transactionCount: 1 }
    ],
    split: {
      currency: 'VND',
      personalIncomeMinor: 0,
      personalExpenseMinor: 45_000,
      businessIncomeMinor: 0,
      businessExpenseMinor: 0,
      unclassifiedExpenseMinor: 200_000
    },
    pendingCount: 1,
    from,
    to
  };
}

export function demoTransactions(): TxnDto[] {
  return txns;
}

export function demoPending(): TxnDto[] {
  return txns.filter((t) => t.status === 'pending');
}

export function demoUnclassified(): TxnDto[] {
  return txns.filter(
    (t) => t.status === 'confirmed' && t.amountMinor < 0 && t.scope === null
  );
}

export function demoCategories(): CategoryDto[] {
  return categories;
}

export function demoAccounts(): AccountDto[] {
  return accounts;
}

export function demoScopeOverview(year: number): YearComparisonDto {
  const current = monthPoints(year);
  const previous = monthPoints(year - 1).map((point) => ({
    ...point,
    personalExpenseMinor: Math.round(point.personalExpenseMinor * 1.12),
    businessExpenseMinor: Math.round(point.businessExpenseMinor * 0.8)
  }));
  return {
    year,
    currency: 'VND',
    current,
    previous,
    currentPersonalMinor: current.reduce((sum, p) => sum + p.personalExpenseMinor, 0),
    previousPersonalMinor: previous.reduce((sum, p) => sum + p.personalExpenseMinor, 0),
    currentBusinessMinor: current.reduce((sum, p) => sum + p.businessExpenseMinor, 0),
    previousBusinessMinor: previous.reduce((sum, p) => sum + p.businessExpenseMinor, 0)
  };
}

export function demoBusinessReport(month: string): BusinessReportDto {
  const prefix = month || todayIso().slice(0, 7);
  const rows = businessRows.map((row) => ({
    ...row,
    occurredDate: `${prefix}-${row.occurredDate.slice(8)}`
  }));
  return {
    month: prefix,
    currency: 'VND',
    from: `${prefix}-01`,
    to: `${prefix}-28`,
    rows,
    rowCount: rows.length,
    totalMinor: rows.reduce((sum, row) => sum - row.baseAmountMinor, 0),
    vatMinor: rows.reduce((sum, row) => sum + row.vatBaseMinor, 0),
    reimbursableMinor: rows
      .filter((row) => row.reimbursable)
      .reduce((sum, row) => sum - row.baseAmountMinor, 0),
    reportedCount: rows.filter((row) => row.reportedAt).length
  };
}

export function demoLatestFxRate(base: string): { rateNum: number; rateDen: number } | null {
  return base === 'USD'
    ? { rateNum: 25_400, rateDen: 1 }
    : base === 'CNY'
      ? { rateNum: 3_512, rateDen: 1 }
      : null;
}
