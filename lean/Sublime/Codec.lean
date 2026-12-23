import Sublime.Model
/-! Ternary extensions, rank and select over lists. Mirrors
`src/vale/trits.rs`. Fragments are numbers below 4 and `3` is the delimiter. -/
namespace Sublime

/-! ## Digits -/

/-- Base-3 digits, least significant first, without leading zeros. -/
def trits (n : Nat) : List Nat :=
  if h : n = 0 then [] else n % 3 :: trits (n / 3)
termination_by n
decreasing_by omega

def value : List Nat → Nat
  | [] => 0
  | d :: ds => d + 3 * value ds

theorem trits_zero : trits 0 = [] := by rw [trits]; rfl
theorem trits_pos {n : Nat} (h : n ≠ 0) : trits n = n % 3 :: trits (n / 3) := by
  rw [trits, dite_eq_right h]

theorem digits_terminate {n : Nat} (h : n ≠ 0) : n / 3 < n ∧ 0 < (trits n).length := by
  rw [trits_pos h]; simp; omega

theorem value_trits (n : Nat) : value (trits n) = n := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    by_cases h : n = 0
    · subst h; rw [trits_zero]; rfl
    · rw [trits_pos h, value, ih _ (by omega)]; omega

theorem trits_lt (n : Nat) : ∀ d ∈ trits n, d < 3 := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    by_cases h : n = 0
    · subst h; rw [trits_zero]; simp
    · rw [trits_pos h]
      intro d hd
      rcases List.mem_cons.mp hd with rfl | hd
      · omega
      · exact ih _ (by omega) d hd

/-- The decoder's acceptance test: proper digits, top digit non-zero. -/
def Canonical : List Nat → Prop
  | [] => True
  | [d] => d < 3 ∧ d ≠ 0
  | d :: ds => d < 3 ∧ Canonical ds

theorem canonical_value_pos : ∀ {ds : List Nat}, ds ≠ [] → Canonical ds → 0 < value ds
  | [d], _, h => by simp only [Canonical, value] at *; omega
  | d :: e :: ds, _, h => by
    have := canonical_value_pos (ds := e :: ds) (by simp) h.2
    simp only [value] at *; omega

/-- Distinct accepted digit strings denote distinct numbers. -/
theorem trits_value : ∀ {ds : List Nat}, Canonical ds → trits (value ds) = ds
  | [], _ => trits_zero
  | [d], h => by
    simp only [Canonical] at h
    have : value [d] = d := by simp [value]
    rw [this, trits_pos h.2, Nat.mod_eq_of_lt h.1, Nat.div_eq_of_lt h.1, trits_zero]
  | d :: e :: ds, h => by
    have ih := trits_value (ds := e :: ds) h.2
    have pos := canonical_value_pos (ds := e :: ds) (by simp) h.2
    have lt := h.1
    rw [value, trits_pos (by omega), show (d + 3 * value (e :: ds)) % 3 = d by omega,
      show (d + 3 * value (e :: ds)) / 3 = value (e :: ds) by omega, ih]

theorem trits_length {n k : Nat} (h : n < 3 ^ k) : (trits n).length ≤ k := by
  induction k generalizing n with
  | zero => have : n = 0 := by simpa using h
            subst this; rw [trits_zero]; simp
  | succ k ih =>
    by_cases hz : n = 0
    · subst hz; rw [trits_zero]; simp
    · rw [trits_pos hz, List.length_cons]
      have := ih (n := n / 3) (by rw [Nat.pow_succ] at h; omega)
      omega

theorem max_fragments {n : Nat} (h : n < 2 ^ 64) : (trits n).length ≤ 41 :=
  trits_length (Nat.lt_trans h (by decide))

/-! ## Fragments -/

/-- Exchange the two bits of a fragment. -/
def swap (c : Nat) : Nat := c % 2 * 2 + c / 2

theorem swap_swap {c : Nat} (h : c < 4) : swap (swap c) = c := by unfold swap; omega
theorem swap_lt {c : Nat} (h : c < 4) : swap c < 4 := by unfold swap; omega
theorem swap_delimiter {c : Nat} (h : c < 4) : swap c = 3 ↔ c = 3 := by unfold swap; omega

def encode (n : Nat) : List Nat := (trits n).map swap ++ [3]

theorem unique_delimiter (n : Nat) : 3 ∉ (trits n).map swap := by
  intro h
  obtain ⟨d, hd, e⟩ := List.mem_map.mp h
  have := trits_lt n d hd
  have := (swap_delimiter (by omega)).mp e
  omega

theorem decode_encode (n : Nat) : value (((trits n).map swap).map swap) = n := by
  have : ((trits n).map swap).map swap = trits n := by
    rw [List.map_map]
    conv => rhs; rw [← List.map_id (trits n)]
    exact List.map_congr_left fun d hd => swap_swap (by have := trits_lt n d hd; omega)
  rw [this, value_trits]

/-- Position of the `k`-th delimiter. -/
def select : List Nat → Nat → Option Nat
  | [], _ => none
  | f :: fs, k =>
    if f = 3 then
      match k with
      | 0 => some 0
      | k + 1 => (select fs k).map (· + 1)
    else (select fs k).map (· + 1)

theorem select_skip {a : List Nat} (h : 3 ∉ a) (b : List Nat) :
    select (a ++ 3 :: b) 0 = some a.length ∧
    ∀ k, select (a ++ 3 :: b) (k + 1) = (select b k).map (· + (a.length + 1)) := by
  induction a with
  | nil => constructor <;> simp [select]
  | cons x a ih =>
    simp only [List.mem_cons, not_or] at h
    have hx : ¬ x = 3 := fun e => h.1 e.symm
    obtain ⟨p, q⟩ := ih h.2
    constructor
    · simp [select, hx, p]
    · intro k
      simp only [List.cons_append, select, hx, ite_false, q k, Option.map_map, List.length_cons]
      congr 1

/-- The extension pool of a chunk with non-zero high parts `hs`. -/
def pool (hs : List Nat) : List Nat := hs.flatMap encode

/-- Offset at which the extension of `hs[k]` starts. -/
def offset (hs : List Nat) (k : Nat) : Nat := (pool (hs.take k)).length

theorem select_rank (rest : List Nat) : ∀ (hs : List Nat) (k : Nat) (hk : k < hs.length),
    select (pool hs ++ rest) k = some (offset hs k + (trits hs[k]).length) := by
  intro hs
  induction hs with
  | nil => intro k hk; simp at hk
  | cons x hs ih =>
    intro k hk
    have shape : pool (x :: hs) ++ rest = (trits x).map swap ++ 3 :: (pool hs ++ rest) := by
      simp [pool, encode]
    obtain ⟨p, q⟩ := select_skip (unique_delimiter x) (pool hs ++ rest)
    rw [shape]
    cases k with
    | zero => rw [p]; simp [offset, pool]
    | succ k =>
      rw [q, ih k (by simpa using hk)]
      simp [offset, pool, encode]; omega

theorem offset_succ (hs : List Nat) (k : Nat) (hk : k < hs.length) :
    offset hs (k + 1) = offset hs k + (trits hs[k]).length + 1 := by
  unfold offset pool
  rw [List.take_succ_eq_append_getElem hk, List.flatMap_append, List.length_append]
  simp [encode]; omega

/-- Extensions occupy disjoint, consecutive ranges. -/
theorem segment_disjoint (hs : List Nat) {i j : Nat} (h : i < j) (hj : j < hs.length) :
    offset hs i + (trits (hs[i]'(by omega))).length < offset hs j := by
  induction j with
  | zero => omega
  | succ j ih =>
    rw [offset_succ hs j (by omega)]
    by_cases e : i = j
    · subst e; omega
    · have := ih (by omega) (by omega); omega

theorem pool_slice (rest : List Nat) : ∀ (hs : List Nat) (k : Nat) (hk : k < hs.length),
    ((pool hs ++ rest).drop (offset hs k)).take (trits hs[k]).length =
      (trits hs[k]).map swap := by
  intro hs
  induction hs with
  | nil => intro k hk; simp at hk
  | cons x hs ih =>
    intro k hk
    cases k with
    | zero =>
      have : (trits x).length = ((trits x).map swap).length := by simp
      simp only [offset, pool, List.take_zero, List.flatMap_nil, List.length_nil, List.drop_zero,
        List.flatMap_cons, encode, List.append_assoc, List.getElem_cons_zero]
      rw [this, List.take_left]
    | succ k =>
      have shape : pool (x :: hs) ++ rest = encode x ++ (pool hs ++ rest) := by simp [pool]
      have off : offset (x :: hs) (k + 1) = (encode x).length + offset hs k := by
        simp [offset, pool]
      rw [shape, off, ← List.drop_drop, List.drop_left]
      simpa using ih k (by simpa using hk)

/-- Decode the `m`-th extension the way `read_high` does. -/
def readHigh (fs : List Nat) (m : Nat) : Option Nat :=
  (if m = 0 then some 0 else (select fs (m - 1)).map (· + 1)).bind fun start =>
    (select fs m).bind fun stop => some (value (((fs.drop start).take (stop - start)).map swap))

theorem read_high_pool (rest hs : List Nat) (m : Nat) (hm : m < hs.length) :
    readHigh (pool hs ++ rest) m = some hs[m] := by
  have start : (if m = 0 then some 0 else (select (pool hs ++ rest) (m - 1)).map (· + 1)) =
      some (offset hs m) := by
    cases m with
    | zero => simp [offset, pool]
    | succ m =>
      have := select_rank rest hs m (by omega)
      simp only [Nat.add_one_sub_one, this, offset_succ hs m (by omega)]; simp
  unfold readHigh
  rw [start, select_rank rest hs m hm]
  simp only [Option.bind_some, Nat.add_sub_cancel_left]
  rw [pool_slice rest hs m hm, decode_encode]

/-! ## Ranks -/

def flags (highs : List Nat) : List Bool := highs.map (· != 0)
def nonzero (highs : List Nat) : List Nat := highs.filter (· != 0)

/-- The extension of counter `i` is number `rank i` in the pool. -/
theorem rank_before : ∀ (highs : List Nat) (i : Nat) (hi : i < highs.length), highs[i] ≠ 0 →
    (nonzero highs)[countTrue ((flags highs).take i)]? = some highs[i] := by
  intro highs
  induction highs with
  | nil => intro i hi; simp at hi
  | cons x highs ih =>
    intro i hi nz
    cases i with
    | zero =>
      have : (x != 0) = true := by simpa using nz
      simp [nonzero, countTrue, this]
    | succ i =>
      have := ih i (by simpa using hi) (by simpa using nz)
      by_cases hx : x = 0
      · subst hx; simpa [nonzero, flags, countTrue] using this
      · simpa [nonzero, flags, countTrue, hx] using this

theorem stub_join (v s : Nat) : v % 2 ^ s + 2 ^ s * (v / 2 ^ s) = v := stub_roundtrip v s

/-- Reading any counter of a packed chunk returns the packed value. -/
theorem read_pack (rest : List Nat) (s : Nat) (vs : List Nat) (i : Nat) (hi : i < vs.length) :
    let highs := vs.map (· / 2 ^ s)
    (if (flags highs)[i]? = some true then
      (readHigh (pool (nonzero highs) ++ rest) (countTrue ((flags highs).take i))).map
        fun high => vs[i] % 2 ^ s + 2 ^ s * high
    else some (vs[i] % 2 ^ s)) = some vs[i] := by
  intro highs
  have len : i < highs.length := by simpa [highs] using hi
  have at_i : highs[i] = vs[i] / 2 ^ s := by simp [highs]
  have join := stub_join vs[i] s
  by_cases z : vs[i] / 2 ^ s = 0
  · have : ¬ (flags highs)[i]? = some true := by simp [flags, highs, hi, z]
    rw [ite_eq_right this]
    rw [z, Nat.mul_zero, Nat.add_zero] at join
    rw [join]
  · have : (flags highs)[i]? = some true := by simp [flags, highs, hi, z]
    rw [ite_eq_left this]
    have r := rank_before highs i len (by rw [at_i]; exact z)
    obtain ⟨lt, eq⟩ := List.getElem?_eq_some_iff.mp r
    rw [read_high_pool rest _ _ lt, eq, at_i, Option.map_some, join]

end Sublime
