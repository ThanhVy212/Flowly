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

/// Parse an amount typed in the Add form into signed minor units (same rules as
/// the Rust `parse_amount_minor`, simplified for form input). Used only for the
/// client-side duplicate hint; the backend still does the authoritative parse.
export function parseAmountMinor(raw: string, currency: string): number | null {
  const exponent = EXPONENTS[currency] ?? 2;
  let text = raw.trim();
  if (!text) return null;
  let sign = 1;
  if (text.startsWith('(') && text.endsWith(')')) {
    sign = -1;
    text = text.slice(1, -1).trim();
  }
  if (text.startsWith('-') || text.endsWith('-')) {
    sign = -1;
    text = text.replace(/^-/, '').replace(/-$/, '').trim();
  } else if (text.startsWith('+')) {
    text = text.slice(1).trim();
  }
  text = text.replace(/(vnd|vnđ|usd|eur|jpy|đ|₫|\$)/gi, '').trim();
  if (!/^[\d.,\s]+$/.test(text)) return null;
  const cleaned = text.replace(/\s+/g, '');
  if (exponent === 0) {
    const digits = cleaned.replace(/[.,]/g, '');
    if (!/^\d+$/.test(digits)) return null;
    return sign * Number(digits);
  }
  const lastSep = Math.max(cleaned.lastIndexOf('.'), cleaned.lastIndexOf(','));
  let intPart = cleaned;
  let fracPart = '';
  if (lastSep >= 0 && cleaned.length - lastSep - 1 === exponent) {
    intPart = cleaned.slice(0, lastSep);
    fracPart = cleaned.slice(lastSep + 1);
  }
  const intDigits = intPart.replace(/[.,]/g, '');
  if (!/^\d+$/.test(intDigits) || !/^\d*$/.test(fracPart)) return null;
  const frac = fracPart.padEnd(exponent, '0').slice(0, exponent);
  return sign * (Number(intDigits) * 10 ** exponent + Number(frac || '0'));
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
