### hypercase report

**2 cases fail** · 13 cases changed · 1 corpus check's findings changed

[The view of this change](<https://example.com/view/sheets.html>)

From `3ee72175ded5` to `e8c655d981bf`, over the corpus root `step09`.

<details><summary>2 cases fail at <code>e8c655d981bf</code></summary>

- `sheet/negative/variant/positive` `calc`: `panicked`
- `sheet/twice/perturbation/looped` `format`: `passed`, closed gap: Prints the reference to itself as \=A1\. Waits on [sheets\#7](<https://example.com/sheets/issues/7>)\.

</details>

<details><summary>1 corpus check's findings changed</summary>

`step09` `codes`: Every code the formula evaluator defines is the code of some case\'s error\.

```diff
+ S202
```

</details>

<details><summary>13 cases changed: 2 outcome changed, 5 appeared, 2 disappeared, 4 bytes changed</summary>

**outcome changed: 2**

<details><summary><code>sheet/div</code> <code>calc</code>: <code>passed</code> to <code>passed; codes S202</code></summary>

`error.txt` added, +1 -0

```diff
+ C1: division by zero
```

`stdout.txt` removed, +0 -1

```diff
- 1,0,#DIV/0!
```

Its inputs file changed.

</details>

<details><summary><code>sheet/div</code> <code>evaluate</code>: <code>passed</code> to <code>passed div-zero</code></summary>

No file other than its outcome changed.

</details>

**appeared: 5**

<details><summary><code>sheet/ratio</code> <code>calc</code>: <code>passed</code></summary>

`stdout.txt` added, +1 -0

```diff
+ 0.25,1,4
```

Its inputs file was added.

</details>

<details><summary><code>sheet/ratio</code> <code>evaluate</code>: <code>passed</code></summary>

`values.txt` added, +3 -0

```diff
+ A1 0.25
+ B1 1
+ C1 4
```

Its inputs file was added.

</details>

<details><summary><code>sheet/ratio</code> <code>format</code>: <code>passed</code></summary>

`formulas.txt` added, +1 -0

```diff
+ A1 =B1 / C1
```

Its inputs file was added.

</details>

<details><summary><code>sheet/ratio</code> <code>parse</code>: <code>passed</code></summary>

Its inputs file was added.

</details>

<details><summary><code>sheet/ratio</code> <code>resolve</code>: <code>passed</code></summary>

Its inputs file was added.

</details>

**disappeared: 2**

<details><summary><code>sheet/blank</code> <code>format</code>: <code>skipped no formulas</code></summary>

No file other than its outcome changed.

</details>

<details><summary><code>sheet/blank</code> <code>parse</code>: <code>passed</code></summary>

Its inputs file was removed.

</details>

**bytes changed: 4**

<details><summary><code>sheet/loop</code> <code>calc</code>: <code>passed; codes S201</code></summary>

Flaws: `circular`

`error.txt` changed, +1 -1

```diff
- A1 -> B1 -> A1: cycle
+ cycle: A1 -> B1 -> A1
    sheet/A1:1: =B1
    sheet/B1:1: =A1
```

</details>

<details><summary><code>sheet/loop</code> <code>resolve</code>: <code>passed; codes S201</code></summary>

Flaws: `circular`

`error.txt` changed, +1 -1

```diff
- A1 -> B1 -> A1: cycle
+ cycle: A1 -> B1 -> A1
    sheet/A1:1: =B1
    sheet/B1:1: =A1
```

</details>

<details><summary><code>sheet/twice/variant/cycle</code> <code>calc</code>: <code>passed; codes S201</code></summary>

Flaws: `circular`

`error.txt` changed, +1 -1

```diff
- A1 -> B1 -> A1: cycle
+ cycle: A1 -> B1 -> A1
    sheet/A1:1: =B1*2
    sheet/B1:1: =A1
```

</details>

<details><summary><code>sheet/twice/variant/cycle</code> <code>resolve</code>: <code>passed; codes S201</code></summary>

Flaws: `circular`

`error.txt` changed, +1 -1

```diff
- A1 -> B1 -> A1: cycle
+ cycle: A1 -> B1 -> A1
    sheet/A1:1: =B1*2
    sheet/B1:1: =A1
```

</details>

</details>
