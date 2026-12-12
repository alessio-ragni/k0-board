Found it: `total()` **subtracted** the discount twice. Once in the loop, and again at the end.

| Case | Before | After |
|---|---|---|
| No discount | 120.00 | 120.00 |
| 10% off | 96.00 | 108.00 |
| Two items, one discounted | 171.00 | 180.50 |

```js
export function total(items) {
  const sum = items.reduce((all, item) => all + item.price * item.count, 0)
  return round(sum - discount(items)) // the discount, once
}
```

- The fix is in [src/totals.js](src/totals.js), one line.
- The case that was missing is in [test/totals.test.js](test/totals.test.js).
- All **42 tests** pass.
