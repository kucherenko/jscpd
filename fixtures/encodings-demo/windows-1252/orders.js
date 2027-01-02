// Größe der Bestellung
export function invoiceTotal(items, rate) {
  let sum = 0;
  for (const item of items) {
    if (item.price > 10 && item.count !== 0) {
      sum += item.price * item.count;
    } else {
      sum -= item.discount / 2;
    }
  }
  return { sum, tax: sum * rate, when: Date.now() };
}
