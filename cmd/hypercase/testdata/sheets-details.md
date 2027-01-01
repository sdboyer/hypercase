### hypercase report

**2 hypercases fail** · 8 hypercases changed · 5 hypercases appeared · 1 corpus check's findings changed

From `606a5322e065` to `f4caf9160657`, over the corpus root `step09`.

<details><summary>2 hypercases fail at <code>f4caf9160657</code></summary>

- `sheet/negative/variant/positive` `calc/go`: `panicked`
- `sheet/twice/perturbation/looped/go` `format/go`: `passed`, closed gap: Prints the reference to itself as \=A1\. Waits on [sheets\#7](<https://example.com/sheets/issues/7>)\.

</details>

<details><summary>1 corpus check's findings changed</summary>

`step09` `codes`: Every code the formula evaluator defines is the code of some hypercase\'s error\.

```diff
+ S202
```

</details>

<details><summary>8 hypercases changed: 2 outcome changed, 2 disappeared, 4 bytes changed</summary>

**outcome changed: 2**

- `sheet/div` `calc/go`: `passed` to `passed; codes S202`
  - `error.txt` added, +1 -0
  - `stdout.txt` removed, +0 -1
  - Its inputs file changed
- `sheet/div` `evaluate/go`: `passed` to `passed div-zero`

**disappeared: 2**

- `sheet/blank` `format/go`: `skipped no formulas`
- `sheet/blank` `parse/go`: `passed`
  - Its inputs file was removed

**bytes changed: 4**

- `sheet/loop` `calc/go`: `passed; codes S201`
  - Flaws: `circular`
  - `error.txt` changed, +1 -1
- `sheet/loop` `resolve/go`: `passed; codes S201`
  - Flaws: `circular`
  - `error.txt` changed, +1 -1
- `sheet/twice/variant/cycle` `calc/go`: `passed; codes S201`
  - Flaws: `circular`
  - `error.txt` changed, +1 -1
- `sheet/twice/variant/cycle` `resolve/go`: `passed; codes S201`
  - Flaws: `circular`
  - `error.txt` changed, +1 -1

</details>

<details><summary>5 hypercases appeared</summary>

- `sheet/ratio`: `calc/go`, `evaluate/go`, `format/go`, `parse/go`, `resolve/go`

</details>
