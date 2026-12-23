import Sublime.Bits
/-! Local carry and borrow. Mirrors `insert` and `remove` in
`src/vale/bits.rs` and the digit loops of `carry` and `borrow` in
`src/vale/trits.rs`. -/
namespace Sublime

/-! ## Moving the pool -/

def insertBits (ws : Words) (pos len : Nat) (v : BitVec 64) : Words :=
  put (fun w =>
    if w < pos / 64 then ws w
    else if w = pos / 64 then
      (ws w &&& lowMask (pos % 64)) ||| ((ws w &&& ~~~(lowMask (pos % 64))) <<< len)
    else (ws w <<< len) ||| (ws (w - 1) >>> (64 - len))) pos len v

def removeBits (ws : Words) (pos len : Nat) : Words := fun w =>
  let moved := (ws w >>> len) ||| (ws (w + 1) <<< (64 - len))
  if w < pos / 64 then ws w
  else if w = pos / 64 then
    (ws w &&& lowMask (pos % 64)) ||| (moved &&& ~~~(lowMask (pos % 64)))
  else moved

/-- Opening a gap keeps everything below it and moves everything above. -/
theorem pool_shift_preserves (ws : Words) {pos len : Nat} (h0 : 0 < len) (hl : len < 64)
    (v : BitVec 64) (i : Nat) :
    bit (insertBits ws pos len v) i =
      if i < pos then bit ws i
      else if i < pos + len then v.getLsbD (i - pos)
      else bit ws (i - len) := by
  have hr : i % 64 < 64 := Nat.mod_lt _ (by omega)
  rw [insertBits, bit_put _ (by omega)]
  by_cases gap : pos ≤ i ∧ i < pos + len
  · rw [ite_eq_left gap, ite_eq_right (by omega), ite_eq_left gap.2]
  · rw [ite_eq_right gap]
    unfold bit
    dsimp only
    by_cases before : i / 64 < pos / 64
    · rw [ite_eq_left before, ite_eq_left (by omega)]
    · rw [ite_eq_right before]
      by_cases same : i / 64 = pos / 64
      · rw [ite_eq_left same]
        simp only [BitVec.getLsbD_or, BitVec.getLsbD_and, BitVec.getLsbD_shiftLeft,
          BitVec.getLsbD_not, getLsbD_lowMask, hr, decide_true, Bool.true_and]
        by_cases low : i % 64 < pos % 64
        · rw [ite_eq_left (show i < pos by omega)]
          have : i % 64 - len < pos % 64 := by omega
          by_cases s : i % 64 < len <;> simp [low, s, this] <;> omega
        · rw [ite_eq_right (show ¬ i < pos by omega), ite_eq_right (show ¬ i < pos + len by omega)]
          have a : (i - len) / 64 = i / 64 := by omega
          have b : (i - len) % 64 = i % 64 - len := by omega
          have c : ¬ i % 64 < len := by omega
          have d : i % 64 - len < 64 := by omega
          have e : ¬ i % 64 - len < pos % 64 := by omega
          simp [low, a, b, c, d, e]
      · rw [ite_eq_right same, ite_eq_right (show ¬ i < pos by omega),
          ite_eq_right (show ¬ i < pos + len by omega)]
        simp only [BitVec.getLsbD_or, BitVec.getLsbD_shiftLeft, BitVec.getLsbD_ushiftRight, hr,
          decide_true, Bool.true_and]
        by_cases s : i % 64 < len
        · have a : (i - len) / 64 = i / 64 - 1 := by omega
          have b : (i - len) % 64 = 64 - len + i % 64 := by omega
          simp [s, a, b]
        · have a : (i - len) / 64 = i / 64 := by omega
          have b : (i - len) % 64 = i % 64 - len := by omega
          have c : (ws (i / 64 - 1)).getLsbD (64 - len + i % 64) = false :=
            BitVec.getLsbD_of_ge _ _ (by omega)
          simp [s, a, b, c]

theorem pool_unshift_preserves (ws : Words) {pos len : Nat} (h0 : 0 < len) (hl : len < 64)
    (i : Nat) : bit (removeBits ws pos len) i = if i < pos then bit ws i else bit ws (i + len) := by
  have hr : i % 64 < 64 := Nat.mod_lt _ (by omega)
  have moved : ((ws (i / 64) >>> len) ||| (ws (i / 64 + 1) <<< (64 - len))).getLsbD (i % 64) =
      bit ws (i + len) := by
    unfold bit
    simp only [BitVec.getLsbD_or, BitVec.getLsbD_ushiftRight, BitVec.getLsbD_shiftLeft, hr,
      decide_true, Bool.true_and]
    by_cases s : i % 64 < 64 - len
    · have a : (i + len) / 64 = i / 64 := by omega
      have b : (i + len) % 64 = len + i % 64 := by omega
      simp [s, a, b]
    · have a : (i + len) / 64 = i / 64 + 1 := by omega
      have b : (i + len) % 64 = i % 64 - (64 - len) := by omega
      have c : (ws (i / 64)).getLsbD (len + i % 64) = false := BitVec.getLsbD_of_ge _ _ (by omega)
      simp [s, a, b, c]
  rw [← moved]
  unfold bit removeBits
  simp only
  by_cases before : i / 64 < pos / 64
  · rw [ite_eq_left before, ite_eq_left (by omega)]
  · rw [ite_eq_right before]
    by_cases same : i / 64 = pos / 64
    · rw [ite_eq_left same, BitVec.getLsbD_or, BitVec.getLsbD_and, BitVec.getLsbD_and,
        BitVec.getLsbD_not, getLsbD_lowMask]
      by_cases low : i % 64 < pos % 64
      · rw [ite_eq_left (show i < pos by omega)]; simp [low, hr]
      · rw [ite_eq_right (show ¬ i < pos by omega)]; simp [low, hr]
    · rw [ite_eq_right same, ite_eq_right (show ¬ i < pos by omega)]

/-! ## Stepping a digit string -/

/-- Twos become zeros until a digit can absorb the carry. -/
def increment : List Nat → List Nat
  | [] => [1]
  | d :: ds => if d = 2 then 0 :: increment ds else (d + 1) :: ds

/-- Zeros become twos until a digit can lend. A leading one disappears. -/
def decrement : List Nat → List Nat
  | [] => []
  | d :: ds => if d = 0 then 2 :: decrement ds else if d = 1 ∧ ds = [] then [] else (d - 1) :: ds

theorem trits_increment (n : Nat) : trits (n + 1) = increment (trits n) := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    by_cases z : n = 0
    · subst z; rw [trits_zero, trits_pos (by omega)]; simp [increment, trits_zero]
    · rw [trits_pos z, trits_pos (by omega), increment]
      by_cases two : n % 3 = 2
      · rw [ite_eq_left two, show (n + 1) % 3 = 0 by omega, show (n + 1) / 3 = n / 3 + 1 by omega,
          ih _ (by omega)]
      · rw [ite_eq_right two, show (n + 1) % 3 = n % 3 + 1 by omega,
          show (n + 1) / 3 = n / 3 by omega]

theorem trits_decrement (n : Nat) : decrement (trits (n + 1)) = trits n := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    rw [trits_pos (by omega), decrement]
    by_cases zero : (n + 1) % 3 = 0
    · rw [ite_eq_left zero, show (n + 1) / 3 = (n / 3) + 1 by omega, ih _ (by omega),
        trits_pos (n := n) (by omega), show n % 3 = 2 by omega]
    · rw [ite_eq_right zero]
      by_cases z : n = 0
      · subst z; simp [trits_zero]
      · have : ¬ ((n + 1) % 3 = 1 ∧ trits ((n + 1) / 3) = []) := by
          rintro ⟨_, e⟩
          have := (digits_terminate (n := (n + 1) / 3) (by omega)).2
          rw [e] at this; simp at this
        rw [ite_eq_right this, trits_pos (n := n) z, show (n + 1) % 3 - 1 = n % 3 by omega,
          show (n + 1) / 3 = n / 3 by omega]

/-- A step changes the length by at most one digit. -/
theorem increment_length (ds : List Nat) :
    (increment ds).length = ds.length ∨ (increment ds).length = ds.length + 1 := by
  induction ds with
  | nil => simp [increment]
  | cons d ds ih => unfold increment; split <;> simp <;> omega

/-- Replacing one extension moves the others without changing them. -/
theorem pool_replace (before after : List Nat) (x : Nat) :
    pool (before ++ x :: after) = pool before ++ encode x ++ pool after := by
  simp [pool]

end Sublime
