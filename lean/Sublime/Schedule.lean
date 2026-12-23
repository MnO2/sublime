import Std
/-! Expansion and contraction thresholds. Mirrors `src/schedule.rs`. -/
namespace Sublime

inductive Growth where
  | fixed
  | sqrt (first : Nat)
  | linear (first : Nat)

/-- One past the largest count. -/
def never : Nat := 18446744073709551616

def Growth.Valid : Growth → Prop
  | .fixed => True
  | .sqrt f => 2 ≤ f
  | .linear f => 2 ≤ f

def capacity : Growth → Nat → Nat
  | .fixed, _ => never
  | .sqrt f, j => min (f * 4 ^ j) never
  | .linear f, j => min (f * 2 ^ j) never

/-- Halfway between the two preceding capacities. -/
def midpoint (c : Nat → Nat) : Nat → Nat
  | 0 => 0
  | 1 => c 0 / 2
  | j + 2 => (c (j + 1) + c j) / 2

def contractBelow : Growth → Nat → Nat
  | .fixed, _ => 0
  | g, j => midpoint (capacity g) j

/-- Counters per row at a level. -/
def width (w0 j : Nat) : Nat := w0 * 2 ^ j

theorem width_pos {w0 : Nat} (h : 0 < w0) (j : Nat) : 0 < width w0 j :=
  Nat.mul_pos h (Nat.two_pow_pos j)

theorem width_succ (w0 j : Nat) : width w0 (j + 1) = 2 * width w0 j := by
  simp only [width, Nat.pow_succ]; rw [← Nat.mul_assoc]; omega

theorem width_dvd (w0 : Nat) {i j : Nat} (h : i ≤ j) : width w0 i ∣ width w0 j :=
  Nat.mul_dvd_mul_left _ (Nat.pow_dvd_pow 2 h)

/-- Capacities rise strictly until they stick at `never`. -/
def Rising (c : Nat → Nat) : Prop :=
  ∀ j, 2 ≤ c j ∧ c j ≤ never ∧ ((c j = never ∧ c (j + 1) = never) ∨ c j + 1 ≤ c (j + 1))

theorem rising_min {f b : Nat} (hf : 2 ≤ f) (hb : 2 ≤ b) :
    Rising fun j => min (f * b ^ j) never := by
  intro j
  have one : 1 ≤ b ^ j := Nat.pow_pos (by omega)
  have two : 2 * 1 ≤ f * b ^ j := Nat.mul_le_mul hf one
  have twice : f * b ^ j * 2 ≤ f * b ^ (j + 1) := by
    rw [Nat.pow_succ, ← Nat.mul_assoc]; exact Nat.mul_le_mul_left _ hb
  have step : ∀ a c : Nat, 2 ≤ a → a * 2 ≤ c → 2 ≤ min a never ∧ min a never ≤ never ∧
      ((min a never = never ∧ min c never = never) ∨ min a never + 1 ≤ min c never) := by
    intro a c _ _; simp only [never, Nat.min_def]; split <;> split <;> omega
  exact step _ _ two twice

theorem capacity_rising {g : Growth} (hg : g.Valid) : Rising (capacity g) := by
  cases g with
  | fixed => intro j; simp [capacity, never]
  | sqrt f => exact rising_min hg (by omega)
  | linear f => exact rising_min hg (by omega)

/-- The level holding `n` items stays within both of its thresholds. -/
def LevelOk (g : Growth) (j n : Nat) : Prop := contractBelow g j ≤ n ∧ n ≤ capacity g j

def levelAfterInsert (g : Growth) (j n : Nat) : Nat := if capacity g j < n + 1 then j + 1 else j
def levelAfterDelete (g : Growth) (j n : Nat) : Nat :=
  if n - 1 < contractBelow g j then j - 1 else j

theorem midpoint_le {c : Nat → Nat} (hc : Rising c) (j : Nat) : midpoint c (j + 1) ≤ c j := by
  cases j with
  | zero => simp only [midpoint]; omega
  | succ j => have := hc j; simp only [midpoint]; omega

theorem midpoint_lt {c : Nat → Nat} (hc : Rising c) (j : Nat)
    (h : midpoint c (j + 1) < never) : midpoint c j < midpoint c (j + 1) := by
  match j with
  | 0 => have := hc 0; simp only [midpoint] at *; omega
  | 1 => have := hc 0; have := hc 1; simp only [midpoint, Nat.zero_add] at *; omega
  | j + 2 => have := hc j; have := hc (j + 1); simp only [midpoint] at *; omega

theorem contract_le_capacity {g : Growth} (hg : g.Valid) (j : Nat) :
    contractBelow g (j + 1) ≤ capacity g j := by
  cases g with
  | fixed => simp [contractBelow]
  | sqrt f => exact midpoint_le (capacity_rising (g := .sqrt f) hg) j
  | linear f => exact midpoint_le (capacity_rising (g := .linear f) hg) j

theorem contract_drop {g : Growth} (hg : g.Valid) (j : Nat) {n : Nat} (fits : n < never)
    (low : contractBelow g (j + 1) ≤ n) (h : n - 1 < contractBelow g (j + 1)) :
    contractBelow g j ≤ n - 1 := by
  cases g with
  | fixed => simp [contractBelow]
  | sqrt f =>
    have := midpoint_lt (capacity_rising (g := .sqrt f) hg) j
    simp only [contractBelow] at *; omega
  | linear f =>
    have := midpoint_lt (capacity_rising (g := .linear f) hg) j
    simp only [contractBelow] at *; omega

theorem contract_zero (g : Growth) : contractBelow g 0 = 0 := by cases g <;> rfl

/-- One expansion always makes enough room. -/
theorem grow_threshold {g : Growth} (hg : g.Valid) {j n : Nat} (ok : LevelOk g j n)
    (fits : n + 1 < never) : LevelOk g (levelAfterInsert g j n) (n + 1) := by
  have := capacity_rising hg j
  have := contract_le_capacity hg j
  unfold levelAfterInsert LevelOk at *
  split <;> omega

/-- One contraction is always enough. -/
theorem shrink_hysteresis {g : Growth} (hg : g.Valid) {j n : Nat} (ok : LevelOk g j n)
    (fits : n < never) : LevelOk g (levelAfterDelete g j n) (n - 1) := by
  unfold levelAfterDelete LevelOk at *
  split
  case isFalse => omega
  case isTrue h =>
    cases j with
    | zero => rw [contract_zero] at h; omega
    | succ j =>
      have := contract_drop hg j fits ok.1 h
      have := contract_le_capacity hg j
      rw [Nat.add_one_sub_one]; omega

/-- Undoing the update that resized the table does not resize it back. -/
theorem no_resize_pingpong {g : Growth} (hg : g.Valid) {j n : Nat} (ok : LevelOk g j n) :
    (capacity g j < n + 1 → levelAfterDelete g (levelAfterInsert g j n) (n + 1) = j + 1) ∧
    (0 < n → n - 1 < contractBelow g j →
      levelAfterInsert g (levelAfterDelete g j n) (n - 1) = j - 1) := by
  have top := contract_le_capacity hg
  unfold LevelOk at ok
  constructor
  · intro h
    have := top j
    have grown : levelAfterInsert g j n = j + 1 := by unfold levelAfterInsert; split <;> omega
    rw [grown]; unfold levelAfterDelete; split <;> omega
  · intro pos h
    have shrunk : levelAfterDelete g j n = j - 1 := by unfold levelAfterDelete; split <;> omega
    rw [shrunk]
    cases j with
    | zero => rw [contract_zero] at h; omega
    | succ j =>
      have := top j
      unfold levelAfterInsert; rw [Nat.add_one_sub_one]; split <;> omega

end Sublime
