# hypercase beside training corpora, and in categorical terms

Two ways of looking at the structure hypercase builds. Neither is needed to
use it. They are for reasoning about where it could go, and much of what
follows is speculative. Where it is, it says so.

The structure, in one paragraph:
- Corpus types are input types, and lifts are functions between them that
  can fail; the type a lift produces is the stage it reaches. Tests are
  the lifts and suites; a suite observes what a lift produces.
- An input and a test name a base case, which has no result. A hypercase
  is a base case taken into more dimensions, such as a language, and only
  a hypercase has a result.
- A flaw is a named fact about an input that the code under test should
  refuse it for. An input states its flaws, and a test reads them to judge
  the code's error.
- A property P classifies inputs: an input's polarity (P, anti-P or neither)
  is a fact about it. Properties are named apart from flaws (#19). A
  hypothesis predicts, test by test, the outcomes of the hypercases of P inputs
  and of anti-P inputs; no test has a polarity of its own (#20).
- A perturbation makes a variant of an input. A pair is an input and a
  variant that differ in P.

## 1. Training corpora and hyperparameters

| hypercase | ML data and evaluation practice |
|---|---|
| a corpus of inputs | a dataset or benchmark |
| a corpus type | a schema or modality |
| a test | the function under evaluation: a model, or a pipeline stage |
| the matrix of outcomes | an evaluation matrix: models × items |
| a property, an input's polarity | a data slice, or an attribute |
| a predicate that classifies inputs | a labeling function |
| a perturbation, and the variant it makes | a perturbation or augmentation, and the item it makes |
| a prediction of the same outcome over pairs | an invariance test |
| a prediction for P or anti-P inputs | a directional expectation |
| a reverse map | data attribution |
| parameters fixed in Go | hyperparameters |

**Slices and labels.** An input's polarity is slice membership. It has two
sources:
1. **Predicates.** These are programmatic labels, as in weak supervision
   (Snorkel's labeling functions). A corpus root has at most one per
   property, so two predicates never label one input.
2. **Statements.** These are manual annotation, in an input's
   `properties` section.

Where both label an input, they must agree, and a disagreement fails the
hypothesis. Weak supervision treats disagreeing labels as noise to model;
here there is no noise, so a disagreement is a bug in the code the
predicate reads, in the predicate, or in the statement. A perturbation
labels no property: labels known by construction, as they are for
synthetic data, are not built for properties (#142).

Flaws are labelled by construction, in a perturbation's `Gives`, and by
hand, in an input's `flaws` section, as properties are by statements. A
perturbation's variant also states each flaw its `Keeps` names that the
base states. But they are no slice: a flaw says what the code should
refuse, and no hypothesis reads one.

**Behavioral testing.** CheckList (Ribeiro et al., 2020) tests NLP models
with three kinds of test, and each has a hypercase counterpart:

| CheckList | What it tests | hypercase |
|---|---|---|
| minimum functionality tests | fixed expected outputs per case | an ordinary golden |
| invariance tests | a perturbation should not change the output | a prediction of the same outcome over pairs |
| directional expectation tests | a perturbation should change the output in a known way | predictions for P and anti-P inputs |

Metamorphic testing (Chen et al., 1998) is the older software-testing form of
the same idea. What hypercase adds is where the claim sits. It is in a
hypothesis, apart from both the inputs and the tests: the inputs are
classified by the property once, and each test the hypothesis names is
checked against that classification. Claims about the changes between two
revisions are not built (#142).

**Hypotheses first.** Stating a hypothesis before reading results is
preregistration. Inference that only explains violations of stated
hypotheses avoids the forking-paths problem: slice an evaluation enough ways
and something always looks significant, and with thousands of hypercases and many
properties it will.

**Attribution.** ML has to estimate which training examples shaped an
output: influence functions, datamodels. A reverse map knows exactly,
because each output declaration states its inputs. The two agree in shape
and differ in kind: one is declared, the other estimated.

**Hyperparameters.** A test's parameters are fixed in Go, as a model's
hyperparameters are fixed for one evaluation. There are two ways to expand
that, and they are not the same:
- **Varying a test's parameters adds a third axis,** inputs × tests ×
  settings, which is a sweep. It multiplies the tests.
- **Parameters carried by the input, an `in/params/` tree,** are per-example
  conditioning, closer to a prompt than to a hyperparameter. They refine the
  inputs.

**Where the analogy breaks.**
- **No noise.** Everything here is deterministic and compared byte for byte.
  ML evaluation is statistical; a hypercase has no noise to average away.
- **No held-out set.** Goldens are committed beside the code, to be read by
  whoever changes it. They are a specification, so "contamination" doesn't
  apply. The risk in its place is an update that accepts whatever the code
  now does. That is why accepting a change in a hypercase's state should take an
  explicit step.

**Speculative: the corpus as training data.** A corpus is a structured,
versioned record. For each input it holds:
- the input itself, and each test's output;
- the code's verdict;
- where each output line came from;
- the input's flaws, and which of them each test read;
- the properties the input states, and each hypothesis's findings: every
  input's polarity, and each prediction its hypercases break.

Across revisions it adds each change's delta, the predictions stated for
it, and whether they held. That is the shape of supervision for agents that
change code. Untested.

## 2. In categorical terms

This part is all speculative. It offers a precise vocabulary, not a claim
that the implementation needs one.

**Types and lifts.**
- Corpus types and stages are objects.
- A lift can fail, so it is a Kleisli arrow `A → E + B` for the error monad
  `E + –`.
- Lifts compose by Kleisli composition.
- A stopped hypercase is what that composition does with a failure: the error
  propagates, lifting stops, and nothing downstream runs.

**Exactly one path.** From each root type there is exactly one path to each
type a suite consumes. In the free category on the lift graph, every
diagram out of a root then commutes trivially: there are never two composites
to compare. Allowing two paths would turn commutativity into a claim to
test: that both routes give the same observation. That would be a test kind
of its own.

**Inputs and hypercases.**
- An input is a global element `x: 1 → R` of its root type `R`.
- Take a test `s` over a type `T`, reached by the path `p: R → T`. Its hypercase
  for `x` is the composite `s ∘ p ∘ x: 1 → E + Out`.
- The matrix evaluates every test at every input. It is an
  Outcome-valued relation between the set of inputs and the set of tests.

**Chaining.** A file lift's committed product, under `via/`, factors the
composite through an intermediate object and records that object's value. A
normal run reads the recorded value, which cuts the composite at that point.
So a change upstream shows at the lift, and not in every test downstream.

**Variants.** A perturbation is an endomorphism `t: R → R` on a root type. It is
partial, because it may decline a base. A pair is `(x, t ∘ x)`.

**The same outcome is invariance.**
- A claim that a test's output "equals base", which is not built, says
  `s ∘ p ∘ t = s ∘ p`. The test is invariant under `t`, so it factors
  through the coequalizer of `id` and `t`.
- A prediction of the same outcome over pairs is the same equation after
  projecting `Out → Outcome`.
- A directional claim is, more generally, equivariance: `s ∘ p ∘ t = g ∘ s ∘
  p` for some `g` on outputs. Metamorphic relations are such squares.

**A hypothesis is a claim about factoring.**
- Input polarity is a map `π_C: Inputs → {P, anti-P, neither}`.
- A hypothesis claims that, for each test it predicts, the outcome
  relation on the P and anti-P inputs factors through `π_C` and its
  prediction for that test.
- Its violations are the hypercases where it doesn't factor.

**Properties across types.**
- Take a predicate `P_A` on `A` and `P_B` on `B` for one property, which
  a corpus root doesn't allow today: it has one predicate per property
  (#142). The property is coherent along a lift `f: A → B` when
  `P_B ∘ f = P_A` wherever `f` succeeds: `f` preserves the property.
- Then `f` carries a pair in `A` to a pair in `B`, and a claim of the same
  outcome about a test over `B` can be checked with pairs made in `A`.
- Where `f` doesn't preserve the property, a conclusion drawn within one type
  doesn't carry across to the other. This is the precise sense in which a
  property can manifest differently in different types.
- Inputs move forward along lifts, covariantly: `A` to `B`. Predicates move
  backward, contravariantly: a predicate on `B` gives one on `A`, `P_B ∘ f`.
  So one predicate, defined at a type that many ladders reach, classifies
  the inputs of every root type upstream of it.
- Across those root types there are no pairs, so the conclusions are
  correlational: across unpaired inputs, does a test's outcome covary with
  the inputs' polarity? Within an archive, pairs give the controlled form of
  the same question.

**Deltas.** Two revisions interpret the same diagram twice. The lift and
suite names stay; the functions behind them change. A delta prediction says
the two interpretations agree on some tests for a change aimed at
P. Loosely, it is a natural transformation between two functors from the
registered diagram into the Kleisli category, the identity on those
tests. None is built (#142).

**Reverse maps.** Each output declaration pairs a forward function with a
backward map, from output lines to input ranges. Forward-and-backward pairs
are what lenses and the other optics formalize. thema's lenses are the same
family, between schema versions instead of between inputs and outputs.
Whether reverse maps compose as optics do, through `via/` products, is
still open: so far a range through a product points at the product's own
lines.
