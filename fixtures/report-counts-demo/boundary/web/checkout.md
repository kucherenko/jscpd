# Checkout

```js
export function total(items, rate) {
  let sum = 0;
  for (const item of items) {
    sum += item.price * item.count;
  }
  return { sum, tax: sum * rate };
}
```

The checkout page shows the same number as the invoice. It is rounded by the
browser, and the currency comes from the profile of the customer.

The name above it is this one:

```js
export function label(user, prefix) {
  const name = user.first + ' ' + user.last;
  if (!prefix) {
    return name.trim();
  }
  return prefix + ': ' + name.toUpperCase();
}
```
