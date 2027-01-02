export function total(items, rate) {
  let sum = 0;
  for (const item of items) {
    if (item.free) continue;
    sum += item.price * item.count;
  }
  const tax = Math.round(sum * rate) / 100;
  return { sum, tax, total: sum + tax };
}
