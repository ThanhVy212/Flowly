const EXPONENTS: Record<string, number> = {
  VND: 0,
  USD: 2,
  EUR: 2,
  JPY: 0
};

export function formatMoney(minor: number, currency: string): string {
  const exponent = EXPONENTS[currency] ?? 2;
  const value = minor / 10 ** exponent;
  try {
    return new Intl.NumberFormat('vi-VN', {
      style: 'currency',
      currency,
      minimumFractionDigits: exponent,
      maximumFractionDigits: exponent
    }).format(value);
  } catch {
    return `${value.toFixed(exponent)} ${currency}`;
  }
}

export function formatSigned(minor: number, currency: string): string {
  const text = formatMoney(Math.abs(minor), currency);
  return minor < 0 ? `-${text}` : `+${text}`;
}

export function accountTypeLabel(type: string): string {
  switch (type) {
    case 'cash':
      return 'Tiền mặt';
    case 'bank':
      return 'Ngân hàng';
    case 'ewallet':
      return 'Ví điện tử';
    case 'credit_card':
      return 'Thẻ tín dụng';
    case 'savings':
      return 'Tiết kiệm';
    default:
      return type;
  }
}

export function statusLabel(status: string): string {
  return status === 'pending' ? 'Chờ duyệt' : 'Đã duyệt';
}

/// `2026-12-15` -> `15/12/2026` (Vietnamese convention, matches DateField).
export function formatDate(iso: string): string {
  return iso.length >= 10
    ? `${iso.slice(8, 10)}/${iso.slice(5, 7)}/${iso.slice(0, 4)}`
    : iso;
}

export function todayIso(): string {
  const now = new Date();
  const offset = now.getTimezoneOffset() * 60_000;
  return new Date(now.getTime() - offset).toISOString().slice(0, 10);
}
