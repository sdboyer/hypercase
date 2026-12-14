### hypercase report

**2 cases fail** · 8 cases changed · 5 cases appeared · 1 corpus check's findings changed

[The view of this change](<https://example.com/view/sheets.html>)

From `5a5c1145906c` to `0e23fe0c55ac`, over the corpus root `step09`.

<details><summary>2 cases fail at <code>0e23fe0c55ac</code></summary>

- `sheet/negative/variant/positive` `calc`: `panicked`
- `sheet/twice/perturbation/looped` `format`: `passed`, closed gap: Prints the reference to itself as \=A1\. Waits on [sheets\#7](<https://example.com/sheets/issues/7>)\.

</details>

<details><summary>1 corpus check's findings changed</summary>

`step09` `codes`: Every code the formula evaluator defines is the code of some case\'s error\.

```diff
+ S202
```

</details>

<details><summary>8 cases changed: 2 outcome changed, 2 disappeared, 4 bytes changed</summary>

**outcome changed: 2**

- `sheet/div` `calc`: `passed` to `passed; codes S202`
  - `error.txt` added, +1 -0
  - `stdout.txt` removed, +0 -1
  - Its inputs file changed
- `sheet/div` `evaluate`: `passed` to `passed div-zero`

**disappeared: 2**

- `sheet/blank` `format`: `skipped no formulas`
- `sheet/blank` `parse`: `passed`
  - Its inputs file was removed

**bytes changed: 4**

- `sheet/loop` `calc`: `passed; codes S201`
  - Flaws: `circular`
  - `error.txt` changed, +1 -1
- `sheet/loop` `resolve`: `passed; codes S201`
  - Flaws: `circular`
  - `error.txt` changed, +1 -1
- `sheet/twice/variant/cycle` `calc`: `passed; codes S201`
  - Flaws: `circular`
  - `error.txt` changed, +1 -1
- `sheet/twice/variant/cycle` `resolve`: `passed; codes S201`
  - Flaws: `circular`
  - `error.txt` changed, +1 -1

</details>

<details><summary>5 cases appeared</summary>

- `sheet/ratio`: `calc`, `evaluate`, `format`, `parse`, `resolve`

</details>
