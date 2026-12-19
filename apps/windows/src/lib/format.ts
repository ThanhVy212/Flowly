const EXPONENTS: Record<string, number> = {
  VND: 0,
  USD: 2,
  EUR: 2,
  GBP: 2,
  AUD: 2,
  CAD: 2,
  SGD: 2,
  HKD: 2,
  CNY: 2,
  JPY: 0,
  KRW: 0
};

export const BASE_CURRENCY = 'VND';

export interface FxRate {
  num: number;
  den: number;
}

export function currencyExponent(currency: string): number {
  return EXPONENTS[currency] ?? 2;
}

export function formatMoney(minor: number, currency: string): string {
  const exponent = currencyExponent(currency);
  const value = minor / 10 ** exponent;
  try {
    return new Intl.NumberFormat('vi-VN', {
      style: 'currency',
      currency,
      minimumFractionDigits: exponent,
      maximumFractionDigits: exponent
    })
      .format(value)
      .replace('US$', '$')
      .replace('CN¥', '¥');
  } catch {
    return `${value.toFixed(exponent)} ${currency}`;
  }
}

export function formatSigned(minor: number, currency: string): string {
  const text = formatMoney(Math.abs(minor), currency);
  return minor < 0 ? `-${text}` : `+${text}`;
}

/// Show the original foreign amount and its VND conversion together:
/// `ngoại tệ: 10,00 $ · quy đổi: 254.000 ₫`. VND rows show just the VND amount.
export function formatDual(
  amountMinor: number,
  currency: string,
  baseAmountMinor: number,
  baseCurrency = BASE_CURRENCY
): string {
  if (currency === baseCurrency) return formatMoney(amountMinor, currency);
  return `ngoại tệ: ${formatMoney(amountMinor, currency)} · quy đổi: ${formatMoney(
    baseAmountMinor,
    baseCurrency
  )}`;
}

/// Same as `formatDual` but with an explicit leading sign (+/-) on both amounts.
export function formatDualSigned(
  amountMinor: number,
  currency: string,
  baseAmountMinor: number,
  baseCurrency = BASE_CURRENCY
): string {
  if (currency === baseCurrency) return formatSigned(amountMinor, currency);
  return `ngoại tệ: ${formatSigned(amountMinor, currency)} · quy đổi: ${formatSigned(
    baseAmountMinor,
    baseCurrency
  )}`;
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

const CURRENCY_CODES = /\b(vnd|vnđ|usd|us\$|eur|jpy|gbp|cny|rmb)\b/gi;

/// Parse an amount typed in the Add form into signed minor units (same rules as
/// the Rust `parse_amount_minor`, simplified for form input). Used for preview
/// and the client-side duplicate hint; the backend still does the authoritative parse.
export function parseAmountMinor(raw: string, currency: string): number | null {
  const exponent = currencyExponent(currency);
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
  text = text
    .replace(CURRENCY_CODES, '')
    .replace(/[₫đ¥￥元$€£]/g, '')
    .trim();
  if (/[a-zA-Z\u00C0-\u024F\u1E00-\u1EFF]/.test(text)) return null;
  if (!/^[\d.,\s]+$/.test(text)) return null;
  const cleaned = text.replace(/\s+/g, '');
  const digits = cleaned.replace(/[.,]/g, '');
  if (!digits) return null;
  if (exponent === 0) {
    return sign * Number(digits);
  }
  const lastDot = cleaned.lastIndexOf('.');
  const lastComma = cleaned.lastIndexOf(',');
  const lastSep = Math.max(lastDot, lastComma);
  let intPart = cleaned;
  let fracPart = '';
  if (lastSep >= 0) {
    const onlyOneKind = lastDot < 0 || lastComma < 0;
    const digitsAfter = cleaned.slice(lastSep + 1).replace(/\D/g, '').length;
    const isDecimal = !onlyOneKind || (digitsAfter !== 0 && digitsAfter !== 3);
    if (isDecimal) {
      intPart = cleaned.slice(0, lastSep);
      fracPart = cleaned.slice(lastSep + 1);
    }
  }
  const intDigits = intPart.replace(/[.,]/g, '');
  if (!/^\d+$/.test(intDigits) || !/^\d*$/.test(fracPart)) return null;
  const frac = fracPart.padEnd(exponent, '0').slice(0, exponent);
  return sign * (Number(intDigits) * 10 ** exponent + Number(frac || '0'));
}

/// Parse an FX rate (VND per 1 foreign unit) into a reduced fraction, mirroring
/// Rust `parse_rate_fraction`. Accepts `25400`, `25.400`, `25.400,5`, `3,512.5`.
export function parseFxRate(raw: string): FxRate | null {
  let upper = raw.trim().toUpperCase();
  upper = upper.replace(/VND/g, ' ').replace(/[Đ₫]/g, ' ');
  if (!upper) return null;
  if (/[A-Z]/.test(upper)) return null;
  const cleaned = upper.replace(/[^\d.,]/g, '');
  if (!cleaned) return null;
  const lastSep = Math.max(cleaned.lastIndexOf('.'), cleaned.lastIndexOf(','));
  const sepCount = (cleaned.match(/[.,]/g) ?? []).length;
  const hasDot = cleaned.includes('.');
  const hasComma = cleaned.includes(',');
  const distinct = hasDot && hasComma;
  let intPart = cleaned;
  let fracPart = '';
  if (lastSep >= 0) {
    const digitsAfter = cleaned.slice(lastSep + 1).replace(/\D/g, '').length;
    if (digitsAfter === 0) return null;
    const decimal = distinct
      ? true
      : sepCount === 1
        ? digitsAfter !== 3 && digitsAfter <= 6 && lastSep > 0
        : false;
    if (decimal) {
      intPart = cleaned.slice(0, lastSep);
      fracPart = cleaned.slice(lastSep + 1);
    }
  }
  const intDigits = intPart.replace(/\D/g, '');
  const fracDigits = fracPart.replace(/\D/g, '');
  if (!intDigits && !fracDigits) return null;
  const intVal = intDigits ? Number(intDigits) : 0;
  const denBase = 10n ** BigInt(fracDigits.length);
  const fracVal = fracDigits ? Number(fracDigits) : 0;
  if (!Number.isFinite(intVal) || !Number.isSafeInteger(intVal)) return null;
  let num = BigInt(intVal) * denBase + BigInt(fracVal);
  if (num <= 0n) return null;
  let den = denBase;
  let a = num;
  let b = den;
  while (b !== 0n) {
    const t = a % b;
    a = b;
    b = t;
  }
  const g = a > 0n ? a : 1n;
  num /= g;
  den /= g;
  if (num > BigInt(Number.MAX_SAFE_INTEGER) || den > BigInt(Number.MAX_SAFE_INTEGER)) {
    return null;
  }
  return { num: Number(num), den: Number(den) };
}

/// Rate fraction -> editable input text (e.g. 50801/2 -> `25400.5`).
export function fxRateToInput(rate: FxRate): string {
  if (rate.den <= 0) return '';
  const whole = Math.trunc(rate.num / rate.den);
  let rem = rate.num % rate.den;
  if (rem === 0) return String(whole);
  let frac = '';
  for (let i = 0; i < 6 && rem !== 0; i++) {
    rem *= 10;
    frac += Math.floor(rem / rate.den);
    rem %= rate.den;
  }
  return `${whole}.${frac}`;
}

/// Convert signed minor units to VND using the same integer rounding as Rust
/// `convert_to_vnd` (half away from zero). VND passes through unchanged.
export function convertToVnd(minor: number, currency: string, rate: FxRate): number | null {
  if (currency === 'VND') return minor;
  if (rate.num <= 0 || rate.den <= 0) return null;
  const exponent = currencyExponent(currency);
  const raw = BigInt(Math.round(minor)) * BigInt(rate.num);
  const denominator = BigInt(rate.den) * 10n ** BigInt(exponent);
  const negative = raw < 0n;
  const abs = negative ? -raw : raw;
  let rounded = abs / denominator;
  const remainder = abs % denominator;
  if (remainder * 2n >= denominator) rounded += 1n;
  const signed = negative ? -rounded : rounded;
  const result = Number(signed);
  return Number.isSafeInteger(result) ? result : null;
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
