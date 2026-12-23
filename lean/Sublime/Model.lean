import Std
namespace Sublime
-- One row at the current width. A grow lifts a cell to both descendants.
def liftRow (row : Nat → Nat) (w i : Nat) := row (i % w)
theorem address (h w : Nat) : h % (2*w) % w = h % w :=
  Nat.mod_mod_of_dvd h ⟨2, Nat.mul_comm 2 w⟩

theorem grow_query (row : Nat → Nat) (h w : Nat) :
    liftRow row w (h % (2*w)) = row (h % w) := by
  simp only [liftRow, address]

theorem min_safe {truth a b : Nat} (ha : truth ≤ a) (hb : truth ≤ b) :
    truth ≤ min a b := by omega

theorem add_safe {truth a : Nat} (h : truth ≤ a) :
    truth+1 ≤ a+1 := by omega

theorem sub_safe {truth a : Nat} (h : truth ≤ a) (valid : 0 < truth) :
    truth-1 ≤ a-1 ∧ 0 < a := by omega

-- Signed deltas include valid removals. Base is a frozen snapshot.
theorem fold_delta (p left right da db : Int)
    (a : left = p + da) (b : right = p + db) :
    left + right - p = p + (da + db) := by omega

theorem fold_safe {p left right da db truth : Int}
    (a : left = p + da) (b : right = p + db)
    (hist : truth ≤ p + (da+db)) (nonneg : 0 ≤ truth) :
    0 ≤ left + right - p ∧ truth ≤ left + right - p := by omega

theorem stub_roundtrip (v s : Nat) :
    v % 2^s + 2^s * (v / 2^s) = v := Nat.mod_add_div v (2^s)

theorem trit_roundtrip (v : Nat) :
    v % 3 + 3 * (v / 3) = v := Nat.mod_add_div v 3

def countTrue (bs : List Bool) := (bs.filter id).length
theorem rank_step (xs : List Bool) (b : Bool) :
    countTrue (xs ++ [b]) = countTrue xs + if b then 1 else 0 := by
  cases b <;> simp [countTrue]
end Sublime
