// Keep only formatter configuration, never values or formatted market data.
const fixed = new Map<number, Intl.NumberFormat>();
export function money(value: number, digits = 2) {
  let formatter = fixed.get(digits);
  if (!formatter) {
    formatter = new Intl.NumberFormat("en-US", { maximumFractionDigits: digits, minimumFractionDigits: digits });
    if (fixed.size >= 8) fixed.delete(fixed.keys().next().value!);
    fixed.set(digits, formatter);
  }
  return formatter.format(value);
}

// Fundamental values are already scaled by the engine (including percentages).
export function fundamentalValue(label: string, value: unknown, unit: string, currency: string, locale = "en-US"): string {
  if (value == null || value === "" || (typeof value === "number" && !Number.isFinite(value))) return "—";
  if (typeof value !== "number") return String(value);
  const amount = Math.abs(value);
  const perUnit = /^(Price|EPS|Quartals-EPS|Average Fee|Extraction Cost|Price per TB)$/i.test(label);
  const count = /^(Shares|Transactions|Active Wallets|Holdings|Smart Meter Nodes|Energy Transactions)$/i.test(label);
  const compact = amount >= 1000 && (count || (unit === "money" && !perUnit));
  const digits = count ? 0 : perUnit && amount > 0 && amount < 1 ? 6 : 2;
  const small = amount > 0 && amount < 0.5 * 10 ** -digits;
  const options: Intl.NumberFormatOptions = small ? { notation: "scientific", maximumSignificantDigits: 3 } :
    { notation: compact ? "compact" : "standard", minimumFractionDigits: perUnit && !compact ? digits : 0, maximumFractionDigits: compact ? 2 : digits };
  const suffix = unit === "money" ? currency : unit;
  return new Intl.NumberFormat(locale, options).format(value) + (suffix ? " " + suffix : "");
}

export function tickLabel(value: number, spacing: number, locale = "en-US") {
  const digits = spacing > 0 ? Math.max(0, Math.ceil(-Math.log10(spacing)) + 1) : 6;
  return new Intl.NumberFormat(locale, digits > 12 ? {notation:"scientific", maximumSignificantDigits:16} : {maximumFractionDigits:digits}).format(value);
}
