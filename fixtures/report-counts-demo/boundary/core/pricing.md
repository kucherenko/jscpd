# Pricing

```js
export function total(items, rate) {
  let sum = 0;
  for (const item of items) {
    sum += item.price * item.count;
  }
  return { sum, tax: sum * rate };
}
```

The label is printed next to the total.

```js
export function label(user, prefix) {
  const name = user.first + ' ' + user.last;
  if (!prefix) {
    return name.trim();
  }
  return prefix + ': ' + name.toUpperCase();
}
```
