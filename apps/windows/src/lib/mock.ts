import { formatMoney, todayIso } from './format';
import type {
  AccountDto,
  BackupInfoDto,
  BudgetProgressDto,
  BusinessReportDto,
  CategoryDto,
  CheckpointDriftDto,
  FlowPeriodKind,
  ImportBatchDto,
  RecurringDto,
  SearchTxnInput,
  SourceFlowReportDto,
  SourceFlowPointDto,
  SourceFlowTransactionDto,
  StatusDto,
  SummaryDto,
  TxnDto,
  TxnPageDto,
  WeeklyReportReminderDto,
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
    openingDate: '2026-01-01',
    institution: 'MB Bank',
    last4: '1234',
    archived: false,
    balanceMinor: 1_255_000,
    pendingCount: 1
  },
  {
    id: 'demo-momo',
    name: 'MoMo',
    accountType: 'ewallet',
    currency: 'VND',
    openingMinor: 0,
    openingDate: '2026-01-01',
    institution: null,
    last4: null,
    archived: false,
    balanceMinor: 200_000,
    pendingCount: 0
  }
];

const categories: CategoryDto[] = [
  { id: 'cat-food', name: 'Ăn uống', kind: 'expense', parentId: null, scope: null, sortOrder: 10, isHidden: false },
  { id: 'cat-market', name: 'Đi chợ', kind: 'expense', parentId: 'cat-food', scope: null, sortOrder: 20, isHidden: false },
  { id: 'cat-taxi', name: 'Grab/Taxi', kind: 'expense', parentId: null, scope: null, sortOrder: 30, isHidden: false },
  { id: 'cat-bill', name: 'Hoá đơn', kind: 'expense', parentId: null, scope: null, sortOrder: 40, isHidden: false },
  {
    id: 'cat-equipment',
    name: 'Thiết bị, dụng cụ',
    kind: 'expense',
    parentId: null,
    scope: 'business',
    sortOrder: 50,
    isHidden: false
  },
  {
    id: 'cat-advance',
    name: 'Ứng lương nhân viên',
    kind: 'expense',
    parentId: null,
    scope: 'business',
    sortOrder: 60,
    isHidden: false
  },
  { id: 'cat-salary', name: 'Lương', kind: 'income', parentId: null, scope: null, sortOrder: 70, isHidden: false }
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
    categoryId: 'cat-taxi',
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
    categoryId: 'cat-bill',
    scope: 'personal',
    businessParty: null,
    invoiceNumber: null,
    vatMinor: null,
    reimbursable: false,
    reportedAt: null,
    flag: null
  }
];

// One sample soft-deleted row so the "Thùng rác" tab has something to show in
// browser preview. Real deletions/restores require the Tauri app.
const trashedTxns: TxnDto[] = [
  {
    id: 'demo-txn-trash',
    accountId: 'demo-mb',
    accountName: 'MB Bank',
    currency: 'VND',
    amountMinor: -120_000,
    baseAmountMinor: -120_000,
    fxRateNum: null,
    fxRateDen: null,
    occurredDate: todayIso(),
    note: 'Giao dịch đã xoá (mẫu)',
    status: 'confirmed',
    category: 'Ăn uống',
    categoryId: 'cat-food',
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
    schemaVersion: 6,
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

// ---------------------------------------------------------------------------
// Demo "nguồn tiền" weekly/monthly report and Saturday reminder (browser preview)
// ---------------------------------------------------------------------------

let demoAckedWeekKey: string | null = null;

function localIso(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}

function parseLocalIso(value: string): Date {
  const [year, month, day] = value.split('-').map(Number);
  return new Date(year, (month || 1) - 1, day || 1);
}

function addDays(date: Date, days: number): Date {
  const next = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  next.setDate(next.getDate() + days);
  return next;
}

function shortDmy(date: Date): string {
  return `${String(date.getDate()).padStart(2, '0')}/${String(date.getMonth() + 1).padStart(2, '0')}`;
}

function shortDmyYear(date: Date): string {
  return `${shortDmy(date)}/${date.getFullYear()}`;
}

function mondayOf(date: Date): Date {
  const offset = (date.getDay() + 6) % 7;
  return addDays(date, -offset);
}

interface DemoPeriod {
  key: string;
  label: string;
  from: string;
  to: string;
}

function demoPeriod(kind: FlowPeriodKind, anchor: Date): DemoPeriod {
  if (kind === 'week') {
    const start = mondayOf(anchor);
    const end = addDays(start, 6);
    return {
      key: `week-${localIso(start)}`,
      label: `Tuần ${shortDmy(start)} – ${shortDmyYear(end)}`,
      from: localIso(start),
      to: localIso(end)
    };
  }
  const start = new Date(anchor.getFullYear(), anchor.getMonth(), 1);
  const end = new Date(anchor.getFullYear(), anchor.getMonth() + 1, 0);
  return {
    key: `month-${localIso(start).slice(0, 7)}`,
    label: `Tháng ${String(start.getMonth() + 1).padStart(2, '0')}/${start.getFullYear()}`,
    from: localIso(start),
    to: localIso(end)
  };
}

function shiftDemoAnchor(kind: FlowPeriodKind, anchor: Date, periodsBack: number): Date {
  if (kind === 'week') return addDays(anchor, -7 * periodsBack);
  return new Date(anchor.getFullYear(), anchor.getMonth() - periodsBack, 1);
}

function demoHistoryPoint(kind: FlowPeriodKind, anchor: Date, periodsBack: number): SourceFlowPointDto {
  const period = demoPeriod(kind, shiftDemoAnchor(kind, anchor, periodsBack));
  const variation = periodsBack === 0 ? 1 : 0.72 + ((periodsBack * 37) % 23) / 100;
  const inflow = periodsBack === 0 ? 10_000_000 : Math.round(10_000_000 * variation);
  const outflow = periodsBack === 0 ? 1_345_000 : Math.round(1_345_000 * (0.65 + ((periodsBack * 19) % 17) / 25));
  return {
    key: period.key,
    label: period.label,
    from: period.from,
    to: period.to,
    inflowMinor: inflow,
    outflowMinor: outflow,
    netMinor: inflow - outflow,
    transactionCount: periodsBack === 0 ? 5 : 3
  };
}

function demoFlowDay(period: DemoPeriod, anchor: Date, daysBack: number): string {
  const start = parseLocalIso(period.from);
  const end = parseLocalIso(period.to);
  const clamped = Math.min(Math.max(anchor.getTime(), start.getTime()), end.getTime());
  const day = addDays(new Date(clamped), -daysBack);
  return localIso(day.getTime() < start.getTime() ? start : day);
}

/** Browser-preview invoices/receipts matching the demo cashflow totals:
 * +10.000.000 income and 1.345.000 spent (45k + 1.070k + 85k + 145k). */
function demoFlowTransactions(
  period: DemoPeriod,
  anchor: Date
): SourceFlowTransactionDto[] {
  const salaryDay = demoFlowDay(period, anchor, 4);
  const grabDay = demoFlowDay(period, anchor, 3);
  const cafeDay = demoFlowDay(period, anchor, 2);
  const lunchDay = demoFlowDay(period, anchor, 1);
  const marketDay = demoFlowDay(period, anchor, 0);
  const dayLabel = (iso: string) => {
    const [year, month, day] = iso.split('-');
    return `${day}/${month}/${year}`;
  };
  return [
    {
      id: 'demo-flow-salary',
      occurredDate: salaryDay,
      note: 'Lương tháng 12',
      categoryName: 'Lương',
      accountName: 'MB Bank',
      currency: 'VND',
      amountMinor: 10_000_000,
      baseAmountMinor: 10_000_000,
      fxRateNum: null,
      fxRateDen: null,
      vatMinor: null,
      businessParty: null,
      invoiceNumber: null,
      scope: 'personal',
      details: null,
      hasReceiptImage: false
    },
    {
      id: 'demo-flow-grab',
      occurredDate: grabDay,
      note: 'GRAB* RIDE',
      categoryName: 'Grab/Taxi',
      accountName: 'MB Bank',
      currency: 'VND',
      amountMinor: -45_000,
      baseAmountMinor: -45_000,
      fxRateNum: null,
      fxRateDen: null,
      vatMinor: null,
      businessParty: null,
      invoiceNumber: null,
      scope: 'personal',
      details: null,
      hasReceiptImage: false
    },
    {
      id: 'demo-flow-cafe',
      occurredDate: cafeDay,
      note: 'MOTA CAFE',
      categoryName: 'Ăn uống',
      accountName: 'MoMo',
      currency: 'VND',
      amountMinor: -85_000,
      baseAmountMinor: -85_000,
      fxRateNum: null,
      fxRateDen: null,
      vatMinor: null,
      businessParty: 'MOTA CAFE',
      invoiceNumber: '111800005',
      scope: 'personal',
      details: {
        kind: 'receipt',
        items: [
          {
            name: 'Got-a-kiwi Green Tea (Tra Kiwi)',
            quantity: '1',
            unitPriceMinor: 35_000,
            amountMinor: 35_000
          },
          {
            name: 'Fra vi',
            quantity: '1',
            unitPriceMinor: 30_000,
            amountMinor: 30_000
          },
          {
            name: 'hot de fra vi',
            quantity: '1',
            unitPriceMinor: 30_000,
            amountMinor: 30_000
          }
        ],
        fields: [
          { label: 'Cửa hàng', value: 'MOTA CAFE' },
          { label: 'Ngày', value: dayLabel(cafeDay) },
          { label: 'Số hóa đơn', value: '111800005' },
          { label: 'Tổng tiền', value: formatMoney(85_000, 'VND') },
          { label: 'Giảm giá / tiết kiệm', value: formatMoney(10_000, 'VND') },
          { label: 'Tiền tệ', value: 'VND' }
        ],
        rawText:
          'MOTA CAFE\nHOA DON BAN HANG\nNgay 17/11/18 So: 111800005\n' +
          'Got-a-kiwi Green Tea (Tra Kiwi) 1 35.000 35.000\n' +
          'Fra vi 1 30.000 30.000\nhot de fra vi 1 30.000 30.000\n' +
          'Tong 95.000\nGiam gia 10.000\nKhach tra 85.000',
        source: 'OCR vi-VN'
      },
      hasReceiptImage: false
    },
    {
      id: 'demo-flow-lunch',
      occurredDate: lunchDay,
      note: 'Cơm trưa văn phòng',
      categoryName: 'Ăn uống',
      accountName: 'MoMo',
      currency: 'VND',
      amountMinor: -145_000,
      baseAmountMinor: -145_000,
      fxRateNum: null,
      fxRateDen: null,
      vatMinor: null,
      businessParty: null,
      invoiceNumber: null,
      scope: 'personal',
      details: null,
      hasReceiptImage: false
    },
    {
      id: 'demo-flow-bhx',
      occurredDate: marketDay,
      note: 'Bách Hóa Xanh',
      categoryName: 'Đi chợ',
      accountName: 'MB Bank',
      currency: 'VND',
      amountMinor: -1_070_000,
      baseAmountMinor: -1_070_000,
      fxRateNum: null,
      fxRateDen: null,
      vatMinor: null,
      businessParty: 'Bách Hóa Xanh',
      invoiceNumber: 'BHX-0042',
      scope: 'personal',
      details: {
        kind: 'receipt',
        items: [
          {
            name: 'Thịt heo ba rọi',
            quantity: '1',
            unitPriceMinor: 420_000,
            amountMinor: 420_000
          },
          {
            name: 'Rau củ quả',
            quantity: '1',
            unitPriceMinor: 180_000,
            amountMinor: 180_000
          },
          {
            name: 'Gạo ST25 5kg',
            quantity: '1',
            unitPriceMinor: 320_000,
            amountMinor: 320_000
          },
          {
            name: 'Nước mắm',
            quantity: '2',
            unitPriceMinor: 75_000,
            amountMinor: 150_000
          }
        ],
        fields: [
          { label: 'Cửa hàng', value: 'Bách Hóa Xanh' },
          { label: 'Ngày', value: dayLabel(marketDay) },
          { label: 'Số hóa đơn', value: 'BHX-0042' },
          { label: 'Tổng tiền', value: formatMoney(1_070_000, 'VND') },
          { label: 'Tiền tệ', value: 'VND' }
        ],
        rawText:
          'BACH HOA XANH\nThit heo ba roi 1 420.000\nRau cu qua 1 180.000\n' +
          'Gao ST25 5kg 1 320.000\nNuoc mam 2 75.000 150.000\nTong 1.070.000',
        source: 'OCR vi-VN'
      },
      hasReceiptImage: false
    }
  ];
}

export function demoSourceFlow(
  kind: FlowPeriodKind,
  anchorIso: string,
  history = 8
): SourceFlowReportDto {
  const anchor = parseLocalIso(anchorIso || todayIso());
  const period = demoPeriod(kind, anchor);
  const count = Math.max(0, Math.min(60, history));
  const historyPoints: SourceFlowPointDto[] = [];
  for (let back = count - 1; back >= 0; back -= 1) {
    historyPoints.push(demoHistoryPoint(kind, anchor, back));
  }
  const selected = historyPoints[historyPoints.length - 1] ?? demoHistoryPoint(kind, anchor, 0);
  const transactions = demoFlowTransactions(period, anchor);
  return {
    kind,
    key: period.key,
    label: period.label,
    from: period.from,
    to: period.to,
    currency: 'VND',
    inflowMinor: selected.inflowMinor,
    outflowMinor: selected.outflowMinor,
    netMinor: selected.netMinor,
    transactionCount: selected.transactionCount,
    accounts: [
      {
        accountId: 'demo-mb',
        name: 'MB Bank',
        accountType: 'bank',
        currency: 'VND',
        openingMinor: 1_500_000,
        inflowMinor: 10_000_000,
        outflowMinor: 1_615_000,
        netMinor: 8_385_000,
        closingMinor: 9_885_000,
        inflowBaseMinor: 10_000_000,
        outflowBaseMinor: 1_615_000,
        netBaseMinor: 8_385_000,
        transactionCount: 4
      },
      {
        accountId: 'demo-momo',
        name: 'MoMo',
        accountType: 'ewallet',
        currency: 'VND',
        openingMinor: 0,
        inflowMinor: 500_000,
        outflowMinor: 230_000,
        netMinor: 270_000,
        closingMinor: 270_000,
        inflowBaseMinor: 500_000,
        outflowBaseMinor: 230_000,
        netBaseMinor: 270_000,
        transactionCount: 3
      }
    ],
    incomeSources: [
      {
        categoryId: 'cat-salary',
        name: 'Lương',
        totalMinor: 10_000_000,
        transactionCount: 1
      }
    ],
    transactions,
    history: historyPoints
  };
}

export function demoWeeklyReportReminder(today?: string): WeeklyReportReminderDto {
  const current = parseLocalIso(today || todayIso());
  const daysSinceSaturday = (current.getDay() + 1) % 7;
  const saturday = addDays(current, -daysSinceSaturday);
  const monday = addDays(saturday, -5);
  const sunday = addDays(saturday, 1);
  const weekKey = `week-${localIso(monday)}`;
  const pending = demoAckedWeekKey !== weekKey;
  return {
    weekKey,
    weekLabel: `Tuần ${shortDmy(monday)} – ${shortDmyYear(sunday)}`,
    weekFrom: localIso(monday),
    weekTo: localIso(sunday),
    reportDate: localIso(saturday),
    today: localIso(current),
    isSaturday: daysSinceSaturday === 0,
    pending,
    acknowledged: !pending,
    currency: 'VND',
    inflowMinor: 10_000_000,
    outflowMinor: 1_345_000,
    netMinor: 8_655_000,
    transactionCount: 5
  };
}

export function demoAckWeeklyReport(today?: string): WeeklyReportReminderDto {
  const reminder = demoWeeklyReportReminder(today);
  demoAckedWeekKey = reminder.weekKey;
  return demoWeeklyReportReminder(today);
}

// ---------------------------------------------------------------------------
// Preview data for transaction search, budgets, recurring, import history
// ---------------------------------------------------------------------------

export function demoTransaction(id: string): TxnDto {
  const found = txns.find((txn) => txn.id === id);
  if (!found) throw new Error('Không tìm thấy giao dịch trong dữ liệu mẫu.');
  return found;
}

export function demoSearchTransactions(query: SearchTxnInput = {}): TxnPageDto {
  if (query.merged) return { rows: [], total: 0 };
  const source = query.trashed ? trashedTxns : txns;
  const categoryName = query.categoryId
    ? categories.find((category) => category.id === query.categoryId)?.name
    : undefined;
  const text = (query.text ?? '').trim().toLocaleLowerCase('vi');
  const matched = source.filter((txn) => {
    if (query.status && txn.status !== query.status) return false;
    if (query.accountId && txn.accountId !== query.accountId) return false;
    if (categoryName && txn.category !== categoryName) return false;
    if (query.uncategorized && !(txn.status === 'confirmed' && txn.amountMinor < 0 && !txn.category))
      return false;
    if (query.scope && txn.scope !== query.scope) return false;
    if (query.fromDate && txn.occurredDate < query.fromDate) return false;
    if (query.toDate && txn.occurredDate > query.toDate) return false;
    if (query.hasImage && !txn.hasReceiptImage) return false;
    if (text) {
      const haystack = [
        txn.note ?? '',
        txn.businessParty ?? '',
        txn.invoiceNumber ?? '',
        txn.category ?? '',
        txn.accountName
      ]
        .join(' ')
        .toLocaleLowerCase('vi');
      if (!haystack.includes(text)) return false;
    }
    return true;
  });
  const dir = query.order === 'asc' ? 1 : -1;
  matched.sort((a, b) => {
    if (query.sort === 'amount') {
      const byAmount = (Math.abs(a.baseAmountMinor) - Math.abs(b.baseAmountMinor)) * dir;
      if (byAmount !== 0) return byAmount;
    }
    if (a.occurredDate !== b.occurredDate) {
      return (a.occurredDate < b.occurredDate ? -1 : 1) * dir;
    }
    return a.id.localeCompare(b.id) * dir;
  });
  const offset = Math.max(0, query.offset ?? 0);
  const limit = Math.max(1, query.limit ?? 25);
  return { rows: matched.slice(offset, offset + limit), total: matched.length };
}

export function demoBudgets(month?: string): BudgetProgressDto[] {
  const label = month || todayIso().slice(0, 7);
  const start = `${label}-01`;
  const rows: Array<{
    id: string;
    categoryId: string | null;
    name: string;
    limitMinor: number;
    spentMinor: number;
    forecastMinor: number;
    byCategory: BudgetProgressDto['byCategory'];
  }> = [
    {
      id: 'demo-budget-total',
      categoryId: null,
      name: 'Tổng chi tiêu',
      limitMinor: 6_000_000,
      spentMinor: 2_795_000,
      forecastMinor: 4_500_000,
      byCategory: [
        { categoryId: 'cat-food', name: 'Ăn uống', spentMinor: 1_040_000, transactionCount: 3 },
        { categoryId: 'cat-taxi', name: 'Grab/Taxi', spentMinor: 495_000, transactionCount: 4 },
        { categoryId: 'cat-bill', name: 'Hoá đơn', spentMinor: 1_260_000, transactionCount: 2 }
      ]
    },
    {
      id: 'demo-budget-food',
      categoryId: 'cat-food',
      name: 'Ăn uống',
      limitMinor: 3_000_000,
      spentMinor: 1_040_000,
      forecastMinor: 1_500_000,
      byCategory: [
        { categoryId: 'cat-market', name: 'Đi chợ', spentMinor: 780_000, transactionCount: 2 },
        { categoryId: 'cat-food', name: 'Ăn uống', spentMinor: 260_000, transactionCount: 1 }
      ]
    }
  ];
  return rows.map((row) => {
    const remainingMinor = row.limitMinor - row.spentMinor;
    return {
      budgetId: row.id,
      categoryId: row.categoryId,
      categoryName: row.name,
      startDate: start,
      month: label,
      limitMinor: row.limitMinor,
      spentMinor: row.spentMinor,
      remainingMinor,
      percent: Math.round((row.spentMinor / row.limitMinor) * 100),
      overBudget: remainingMinor < 0,
      rollover: false,
      recurringForecastMinor: row.forecastMinor,
      projectedMinor: row.spentMinor + row.forecastMinor,
      byCategory: row.byCategory
    };
  });
}

export function demoRecurring(): RecurringDto[] {
  const today = todayIso();
  return [
    {
      id: 'demo-recurring-rent',
      name: 'Tiền nhà',
      accountId: 'demo-mb',
      accountName: 'MB Bank',
      categoryId: 'cat-bill',
      categoryName: 'Hoá đơn',
      amountMinor: -4_500_000,
      currency: 'VND',
      rrule: 'FREQ=MONTHLY;INTERVAL=1',
      nextDue: today,
      status: 'active',
      due: true
    },
    {
      id: 'demo-recurring-netflix',
      name: 'Netflix',
      accountId: 'demo-mb',
      accountName: 'MB Bank',
      categoryId: 'cat-bill',
      categoryName: 'Hoá đơn',
      amountMinor: -254_000,
      currency: 'VND',
      rrule: 'FREQ=MONTHLY;INTERVAL=1',
      nextDue: localIso(addDays(parseLocalIso(today), 5)),
      status: 'paused',
      due: false
    }
  ];
}

export function demoImportBatches(): ImportBatchDto[] {
  return [
    {
      id: 'demo-batch-1',
      accountId: 'demo-mb',
      source: 'csv',
      fileName: 'sao-ke-mb-2026-12.csv',
      rowCount: 12,
      status: 'completed',
      error: null,
      importedAt: `${todayIso()}T08:30:00Z`,
      liveCount: 12
    }
  ];
}

export function demoBackupInfo(): BackupInfoDto {
  return {
    createdAt: `${todayIso()}T09:00:00Z`,
    transactionCount: 5,
    pendingCount: 1,
    totalsMinor: [['VND', 1_455_000]]
  };
}
