import Sublime.Codec
/-! Bit fields over 64-bit words. Mirrors `src/vale/bits.rs`: `put` and `get`
use the same shifts and masks, including fields that straddle two words. -/
namespace Sublime

/-- A chunk, as words. Only indices below 8 are used. -/
abbrev Words := Nat → BitVec 64

def bit (ws : Words) (i : Nat) : Bool := (ws (i / 64)).getLsbD (i % 64)

def lowMask (len : Nat) : BitVec 64 := BitVec.ofNat 64 (2 ^ len - 1)

theorem getLsbD_lowMask (len i : Nat) :
    (lowMask len).getLsbD i = (decide (i < 64) && decide (i < len)) := by
  simp [lowMask, BitVec.getLsbD_ofNat, Nat.testBit_two_pow_sub_one]

def put (ws : Words) (pos len : Nat) (v : BitVec 64) : Words := fun w =>
  let shift := pos % 64
  let v := v &&& lowMask len
  if w = pos / 64 then (ws w &&& ~~~(lowMask len <<< shift)) ||| (v <<< shift)
  else if w = pos / 64 + 1 ∧ 64 < shift + len then
    (ws w &&& ~~~(lowMask len >>> (64 - shift))) ||| (v >>> (64 - shift))
  else ws w

def get (ws : Words) (pos len : Nat) : BitVec 64 :=
  let shift := pos % 64
  let low := ws (pos / 64) >>> shift
  (if 64 < shift + len then low ||| ws (pos / 64 + 1) <<< (64 - shift) else low) &&& lowMask len

theorem bit_put (ws : Words) {pos len : Nat} (hl : len ≤ 64) (v : BitVec 64) (i : Nat) :
    bit (put ws pos len v) i =
      if pos ≤ i ∧ i < pos + len then v.getLsbD (i - pos) else bit ws i := by
  have hr : i % 64 < 64 := Nat.mod_lt _ (by omega)
  unfold bit put
  simp only
  by_cases same : i / 64 = pos / 64
  · rw [ite_eq_left same]
    simp only [BitVec.getLsbD_or, BitVec.getLsbD_and, BitVec.getLsbD_not,
      BitVec.getLsbD_shiftLeft, getLsbD_lowMask, hr, decide_true, Bool.true_and]
    by_cases lo : i % 64 < pos % 64
    · have : ¬ (pos ≤ i ∧ i < pos + len) := by omega
      simp [lo, this]
    · have e : i % 64 - pos % 64 = i - pos := by omega
      have : i - pos < 64 := by omega
      simp only [lo, e, this, decide_true, decide_false, Bool.true_and, Bool.not_false]
      by_cases inside : i - pos < len
      · have : pos ≤ i ∧ i < pos + len := by omega
        simp [inside, this]
      · have : ¬ (pos ≤ i ∧ i < pos + len) := by omega
        simp [inside, this]
  · rw [ite_eq_right same]
    by_cases next : i / 64 = pos / 64 + 1 ∧ 64 < pos % 64 + len
    · rw [ite_eq_left next]
      simp only [BitVec.getLsbD_or, BitVec.getLsbD_and, BitVec.getLsbD_not,
        BitVec.getLsbD_ushiftRight, getLsbD_lowMask, hr, decide_true, Bool.true_and]
      have e : 64 - pos % 64 + i % 64 = i - pos := by omega
      rw [e]
      by_cases inside : i - pos < len
      · have : pos ≤ i ∧ i < pos + len := by omega
        have : i - pos < 64 := by omega
        simp [*]
      · have : ¬ (pos ≤ i ∧ i < pos + len) := by omega
        simp [inside, this]
    · rw [ite_eq_right next]
      have : ¬ (pos ≤ i ∧ i < pos + len) := by omega
      rw [ite_eq_right this]

theorem getLsbD_get (ws : Words) {pos len : Nat} (hl : len ≤ 64) (j : Nat) :
    (get ws pos len).getLsbD j = (decide (j < len) && bit ws (pos + j)) := by
  unfold get bit
  simp only [BitVec.getLsbD_and, getLsbD_lowMask]
  by_cases hj : j < len
  · have h64 : j < 64 := by omega
    simp only [hj, h64, decide_true, Bool.and_true, Bool.true_and]
    by_cases here : pos % 64 + j < 64
    · have a : (pos + j) / 64 = pos / 64 := by omega
      have b : (pos + j) % 64 = pos % 64 + j := by omega
      rw [a, b]
      split
      · have : j < 64 - pos % 64 := by omega
        simp [this]
      · simp
    · have a : (pos + j) / 64 = pos / 64 + 1 := by omega
      have b : (pos + j) % 64 = j - (64 - pos % 64) := by omega
      have : 64 < pos % 64 + len := by omega
      rw [a, b, ite_eq_left this]
      have c : ¬ j < 64 - pos % 64 := by omega
      have d : (ws (pos / 64)).getLsbD (pos % 64 + j) = false :=
        BitVec.getLsbD_of_ge _ _ (by omega)
      simp only [BitVec.getLsbD_or, BitVec.getLsbD_ushiftRight, d, BitVec.getLsbD_shiftLeft, h64, c,
        decide_true, decide_false, Bool.not_false, Bool.true_and, Bool.false_or]
  · simp [hj]

theorem get_put_same (ws : Words) {pos len : Nat} (hl : len ≤ 64) (v : BitVec 64) :
    get (put ws pos len v) pos len = v &&& lowMask len := by
  apply BitVec.eq_of_getLsbD_eq
  intro j hj
  rw [getLsbD_get _ hl, bit_put _ hl, BitVec.getLsbD_and, getLsbD_lowMask]
  by_cases h : j < len
  · have : pos ≤ pos + j ∧ pos + j < pos + len := by omega
    simp [h, hj]
  · simp [h]

/-- Fields that share no bit do not affect each other. -/
theorem get_put_other (ws : Words) {pos len pos' len' : Nat} (hl : len ≤ 64) (hl' : len' ≤ 64)
    (v : BitVec 64) (apart : pos + len ≤ pos' ∨ pos' + len' ≤ pos) :
    get (put ws pos len v) pos' len' = get ws pos' len' := by
  apply BitVec.eq_of_getLsbD_eq
  intro j _
  rw [getLsbD_get _ hl', getLsbD_get _ hl', bit_put _ hl]
  by_cases h : j < len'
  · have : ¬ (pos ≤ pos' + j ∧ pos' + j < pos + len) := by omega
    rw [ite_eq_right this]
  · simp [h]

/-! ## Writing a set of disjoint fields -/

structure Field where
  pos : Nat
  len : Nat
  val : Nat

def Field.Apart (a b : Field) : Prop := a.pos + a.len ≤ b.pos ∨ b.pos + b.len ≤ a.pos

def writeOnto (ws : Words) (fs : List Field) : Words :=
  fs.foldl (fun ws f => put ws f.pos f.len (BitVec.ofNat 64 f.val)) ws

def blank : Words := fun _ => 0#64

theorem writeOnto_other (fs : List Field) (small : ∀ f ∈ fs, f.len ≤ 64) (g : Field)
    (hg : g.len ≤ 64) (apart : ∀ f ∈ fs, f.Apart g) (ws : Words) :
    get (writeOnto ws fs) g.pos g.len = get ws g.pos g.len := by
  induction fs generalizing ws with
  | nil => rfl
  | cons f fs ih =>
    show get (writeOnto (put ws f.pos f.len _) fs) _ _ = _
    rw [ih (fun x hx => small x (by simp [hx])) (fun x hx => apart x (by simp [hx])),
      get_put_other _ (small f (by simp)) hg _ (apart f (by simp))]

theorem toNat_masked {len v : Nat} (hl : len ≤ 64) (hv : v < 2 ^ len) :
    (BitVec.ofNat 64 v &&& lowMask len).toNat = v := by
  have : v < 2 ^ 64 := Nat.lt_of_lt_of_le hv (Nat.pow_le_pow_right (by omega) hl)
  have m : 2 ^ len - 1 < 2 ^ 64 := by
    have := Nat.pow_le_pow_right (n := 2) (by omega) hl
    have := Nat.two_pow_pos len
    omega
  simp only [lowMask, BitVec.toNat_and, BitVec.toNat_ofNat]
  rw [Nat.mod_eq_of_lt this, Nat.mod_eq_of_lt m, Nat.and_two_pow_sub_one_eq_mod,
    Nat.mod_eq_of_lt hv]

/-- Every field can be read back from the finished chunk. -/
theorem read_written (fs : List Field) (small : ∀ f ∈ fs, f.len ≤ 64)
    (apart : fs.Pairwise Field.Apart) (g : Field) (hg : g ∈ fs) (fits : g.val < 2 ^ g.len)
    (ws : Words) : (get (writeOnto ws fs) g.pos g.len).toNat = g.val := by
  induction fs generalizing ws with
  | nil => simp at hg
  | cons f fs ih =>
    obtain ⟨first, later⟩ := List.pairwise_cons.mp apart
    have small' := fun x hx => small x (List.mem_cons_of_mem f hx)
    show (get (writeOnto (put ws f.pos f.len _) fs) _ _).toNat = _
    rcases List.mem_cons.mp hg with rfl | hg
    · rw [writeOnto_other fs small' g (small g (by simp))
        (fun x hx => (first x hx).symm), get_put_same _ (small g (by simp)),
        toNat_masked (small g (by simp)) fits]
    · exact ih small' later hg _

/-- Bits outside every field stay as they were, so padding remains zero. -/
theorem padding_zero (fs : List Field) (small : ∀ f ∈ fs, f.len ≤ 64) (i : Nat)
    (outside : ∀ f ∈ fs, i < f.pos ∨ f.pos + f.len ≤ i) (ws : Words) :
    bit (writeOnto ws fs) i = bit ws i := by
  induction fs generalizing ws with
  | nil => rfl
  | cons f fs ih =>
    show bit (writeOnto (put ws f.pos f.len _) fs) i = _
    rw [ih (fun x hx => small x (by simp [hx])) (fun x hx => outside x (by simp [hx])),
      bit_put _ (small f (by simp))]
    have := outside f (by simp)
    rw [ite_eq_right (by omega)]

theorem bit_blank (i : Nat) : bit blank i = false := by simp [bit, blank]

theorem get_eq_zero (ws : Words) {pos len : Nat} (hl : len ≤ 64)
    (zero : ∀ j < len, bit ws (pos + j) = false) : (get ws pos len).toNat = 0 := by
  have : get ws pos len = 0#64 := by
    apply BitVec.eq_of_getLsbD_eq
    intro j _
    rw [getLsbD_get _ hl]
    by_cases h : j < len
    · simp [zero j h]
    · simp [h]
  rw [this]; rfl

/-- The mask trick that finds delimiters: a fragment is `11` exactly if its
low bit survives `x & (x >> 1) & 0x5555…`. -/
theorem delimiter_mask (x : BitVec 64) (k : Nat) (hk : k < 32) :
    (x &&& (x >>> 1) &&& 0x5555555555555555#64).getLsbD (2 * k) =
      (x.getLsbD (2 * k) && x.getLsbD (2 * k + 1)) ∧
    (x &&& (x >>> 1) &&& 0x5555555555555555#64).getLsbD (2 * k + 1) = false := by
  have table : ∀ k < 32, (0x5555555555555555#64).getLsbD (2 * k) = true ∧
      (0x5555555555555555#64).getLsbD (2 * k + 1) = false := by decide
  obtain ⟨a, b⟩ := table k hk
  constructor
  · rw [BitVec.getLsbD_and, BitVec.getLsbD_and, BitVec.getLsbD_ushiftRight, a, Nat.add_comm 1]
    simp
  · rw [BitVec.getLsbD_and, b]; simp

end Sublime
