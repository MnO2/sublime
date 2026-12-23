import Sublime.Bits
import Sublime.Machine
/-! Packed chunks, levels and the refinement to the dense machine. Mirrors
`src/vale/{layout,trits,arena,mod}.rs`. Every place where the implementation
may choose (layout, tail or inline, retuning) is a free parameter, so the
results hold for any tuning policy. -/
namespace Sublime

structure Layout where
  counters : Nat
  stub : Nat
  counters_pos : 0 < counters
  stub_pos : 0 < stub
  narrow : stub < 64
  room : counters * stub + counters ≤ 448

def Layout.pool (l : Layout) : Nat :=
  l.counters * l.stub + l.counters + (l.counters * l.stub + l.counters) % 2
def Layout.fragments (l : Layout) : Nat := (511 - l.pool) / 2

/-! ## Fields of a chunk -/

abbrev Values := Nat → Nat

def highs (l : Layout) (vs : Values) : List Nat :=
  ((List.range l.counters).map vs).map (· / 2 ^ l.stub)

def extension (l : Layout) (vs : Values) : List Nat := pool (nonzero (highs l vs))

def lowFields (l : Layout) (vs : Values) : List Field :=
  ((List.range l.counters).map fun i => ⟨i * l.stub, l.stub, vs i % 2 ^ l.stub⟩) ++
  ((List.range l.counters).map fun i =>
    ⟨l.counters * l.stub + i, 1, if vs i / 2 ^ l.stub = 0 then 0 else 1⟩)

def poolFields (l : Layout) (fs : List Nat) : List Field :=
  (List.range fs.length).map fun k => ⟨l.pool + 2 * k, 2, fs.getD k 0⟩

def inlineWords (l : Layout) (vs : Values) : Words :=
  writeOnto blank (lowFields l vs ++ poolFields l (extension l vs))

/-- A 32-bit index at the start of the pool and the mode bit. -/
def tailFields (l : Layout) (id : Nat) : List Field := [⟨l.pool, 32, id⟩, ⟨511, 1, 1⟩]

def tailWords (l : Layout) (id : Nat) (vs : Values) : Words :=
  writeOnto blank (lowFields l vs ++ tailFields l id)

def stubOf (l : Layout) (ws : Words) (i : Nat) : Nat := (get ws (i * l.stub) l.stub).toNat
def markOf (l : Layout) (ws : Words) (i : Nat) : Bool :=
  (get ws (l.counters * l.stub + i) 1).toNat == 1
def fragmentsOf (l : Layout) (ws : Words) : List Nat :=
  (List.range l.fragments).map fun k => (get ws (l.pool + 2 * k) 2).toNat

theorem slot_fits {i c s : Nat} (h : i < c) : i * s + s ≤ c * s := by
  have := Nat.mul_le_mul_right s (show i + 1 ≤ c from h)
  rwa [Nat.succ_mul] at this

theorem low_bounds (l : Layout) (vs : Values) : ∀ f ∈ lowFields l vs,
    f.pos + f.len ≤ l.counters * l.stub + l.counters ∧ f.val < 2 ^ f.len := by
  intro f hf
  rcases List.mem_append.mp hf with h | h <;> obtain ⟨i, hi, rfl⟩ := List.mem_map.mp h <;>
    have hi := List.mem_range.mp hi
  · have := slot_fits (s := l.stub) hi
    exact ⟨by simp only; omega, Nat.mod_lt _ (Nat.two_pow_pos _)⟩
  · exact ⟨by simp only; omega, by simp only; split <;> omega⟩

theorem low_apart (l : Layout) (vs : Values) : (lowFields l vs).Pairwise Field.Apart := by
  refine List.pairwise_append.mpr ⟨?_, ?_, ?_⟩
  · refine List.pairwise_map.mpr (List.pairwise_lt_range.imp fun {a b} h => Or.inl ?_)
    exact slot_fits h
  · exact List.pairwise_map.mpr (List.pairwise_lt_range.imp fun {a b} h => Or.inl (by simp only; omega))
  · intro a ha b hb
    obtain ⟨i, hi, rfl⟩ := List.mem_map.mp ha
    obtain ⟨j, _, rfl⟩ := List.mem_map.mp hb
    have := slot_fits (s := l.stub) (List.mem_range.mp hi)
    exact Or.inl (by simp only; omega)

theorem pool_ge (l : Layout) : l.counters * l.stub + l.counters ≤ l.pool ∧ l.pool ≤ 448 := by
  have := l.room; unfold Layout.pool; omega

theorem stub_small (l : Layout) (vs : Values) :
    ∀ f ∈ lowFields l vs, f.len ≤ 64 := by
  intro f hf
  rcases List.mem_append.mp hf with h | h <;> obtain ⟨i, _, rfl⟩ := List.mem_map.mp h <;>
    simp only <;> have := l.narrow <;> omega

/-- Anything written behind the bitmap leaves stubs and marks readable. -/
theorem read_low (l : Layout) (vs : Values) (more : List Field)
    (small : ∀ f ∈ more, f.len ≤ 64) (apart : more.Pairwise Field.Apart)
    (behind : ∀ f ∈ more, l.pool ≤ f.pos) {i : Nat} (hi : i < l.counters) :
    let ws := writeOnto blank (lowFields l vs ++ more)
    stubOf l ws i = vs i % 2 ^ l.stub ∧ markOf l ws i = (vs i / 2 ^ l.stub != 0) := by
  have all : (lowFields l vs ++ more).Pairwise Field.Apart :=
    List.pairwise_append.mpr ⟨low_apart l vs, apart, fun a ha b hb => Or.inl (by
      have := (low_bounds l vs a ha).1; have := behind b hb; have := pool_ge l; omega)⟩
  have sm : ∀ f ∈ lowFields l vs ++ more, f.len ≤ 64 := fun f hf =>
    (List.mem_append.mp hf).elim (stub_small l vs f) (small f)
  have read := fun g (hg : g ∈ lowFields l vs) =>
    read_written _ sm all g (List.mem_append_left _ hg) (low_bounds l vs g hg).2 blank
  constructor
  · exact read ⟨i * l.stub, l.stub, vs i % 2 ^ l.stub⟩
      (List.mem_append_left _ (List.mem_map.mpr ⟨i, List.mem_range.mpr hi, rfl⟩))
  · have := read ⟨l.counters * l.stub + i, 1, if vs i / 2 ^ l.stub = 0 then 0 else 1⟩
      (List.mem_append_right _ (List.mem_map.mpr ⟨i, List.mem_range.mpr hi, rfl⟩))
    simp only at this
    simp only [markOf, this]
    by_cases z : vs i / 2 ^ l.stub = 0 <;> simp [z]

theorem pool_lt (hs : List Nat) : ∀ f ∈ pool hs, f < 4 := by
  intro f hf
  obtain ⟨n, _, h⟩ := List.mem_flatMap.mp hf
  rcases List.mem_append.mp h with h | h
  · obtain ⟨d, hd, rfl⟩ := List.mem_map.mp h
    exact swap_lt (by have := trits_lt n d hd; omega)
  · simp at h; omega

theorem pool_fields_ok (l : Layout) (fs : List Nat) :
    (∀ f ∈ poolFields l fs, f.len ≤ 64) ∧ (poolFields l fs).Pairwise Field.Apart ∧
      (∀ f ∈ poolFields l fs, l.pool ≤ f.pos) := by
  refine ⟨?_, ?_, ?_⟩
  · intro f hf; obtain ⟨_, _, rfl⟩ := List.mem_map.mp hf; simp only; omega
  · exact List.pairwise_map.mpr (List.pairwise_lt_range.imp fun h => Or.inl (by simp only; omega))
  · intro f hf; obtain ⟨_, _, rfl⟩ := List.mem_map.mp hf; simp only; omega

theorem fragments_inline (l : Layout) (vs : Values)
    (fits : (extension l vs).length ≤ l.fragments) :
    fragmentsOf l (inlineWords l vs) =
      extension l vs ++ List.replicate (l.fragments - (extension l vs).length) 0 := by
  obtain ⟨small, apart, behind⟩ := pool_fields_ok l (extension l vs)
  have sm : ∀ f ∈ lowFields l vs ++ poolFields l (extension l vs), f.len ≤ 64 := fun f hf =>
    (List.mem_append.mp hf).elim (stub_small l vs f) (small f)
  apply List.ext_getElem
  · simp [fragmentsOf]; omega
  · intro k hk _
    simp only [fragmentsOf, List.length_map, List.length_range] at hk
    simp only [fragmentsOf, List.getElem_map, List.getElem_range]
    by_cases h : k < (extension l vs).length
    · rw [List.getElem_append_left h]
      have all : (lowFields l vs ++ poolFields l (extension l vs)).Pairwise Field.Apart :=
        List.pairwise_append.mpr ⟨low_apart l vs, apart, fun a ha b hb => Or.inl (by
          have := (low_bounds l vs a ha).1; have := behind b hb; have := pool_ge l; omega)⟩
      have e : (extension l vs).getD k 0 = (extension l vs)[k] := by simp [List.getD, h]
      have := read_written _ sm all ⟨l.pool + 2 * k, 2, (extension l vs).getD k 0⟩
        (List.mem_append_right _ (List.mem_map.mpr ⟨k, List.mem_range.mpr h, rfl⟩))
        (by rw [e]; exact pool_lt _ _ (List.getElem_mem h)) blank
      rw [← e]; exact this
    · rw [List.getElem_append_right (by omega), List.getElem_replicate]
      apply get_eq_zero _ (by omega)
      intro j hj
      rw [inlineWords, padding_zero _ sm, bit_blank]
      intro f hf
      rcases List.mem_append.mp hf with hf | hf
      · have := (low_bounds l vs f hf).1; have := pool_ge l; omega
      · obtain ⟨m, hm, rfl⟩ := List.mem_map.mp hf
        have := List.mem_range.mp hm
        simp only; omega

/-! ## Chunks -/

inductive Stored where
  | inline (ws : Words)
  /-- The arena slot is represented by its content, see `Arena` below. -/
  | tail (ws : Words) (high : Nat → Nat)

def Stored.read (l : Layout) : Stored → Nat → Nat
  | .inline ws, i =>
    if markOf l ws i then
      ((readHigh (fragmentsOf l ws) (countTrue ((List.range i).map (markOf l ws)))).map
        fun high => stubOf l ws i + 2 ^ l.stub * high).getD 0
    else stubOf l ws i
  | .tail ws high, i =>
    if markOf l ws i then stubOf l ws i + 2 ^ l.stub * high i else stubOf l ws i

/-- Store counters inline if they fit and `spill` is false. -/
def store (l : Layout) (spill : Bool) (id : Nat) (vs : Values) : Stored :=
  if spill = false ∧ (extension l vs).length ≤ l.fragments then .inline (inlineWords l vs)
  else .tail (tailWords l id vs) fun i => vs i / 2 ^ l.stub

theorem read_inline (l : Layout) (vs : Values)
    (fits : (extension l vs).length ≤ l.fragments) {i : Nat} (hi : i < l.counters) :
    (Stored.inline (inlineWords l vs)).read l i = vs i := by
  obtain ⟨small, apart, behind⟩ := pool_fields_ok l (extension l vs)
  have low := fun {j} (hj : j < l.counters) =>
    read_low l vs (poolFields l (extension l vs)) small apart behind hj
  have marks : (List.range i).map (markOf l (inlineWords l vs)) =
      (flags (highs l vs)).take i := by
    apply List.ext_getElem
    · simp [flags, highs]; omega
    · intro j hj _
      have hj : j < i := by simpa using hj
      simp only [List.getElem_map, List.getElem_range, List.getElem_take, flags, highs]
      exact (low (show j < l.counters by omega)).2
  have flag : (flags (highs l vs))[i]? = some (vs i / 2 ^ l.stub != 0) := by
    simp [flags, highs, hi]
  have spec := read_pack (List.replicate (l.fragments - (extension l vs).length) 0) l.stub
    ((List.range l.counters).map vs) i (by simpa using hi)
  simp only [List.getElem_map, List.getElem_range] at spec
  simp only [Stored.read]
  rw [marks, fragments_inline l vs fits, show stubOf l (inlineWords l vs) i = _ from (low hi).1,
    show markOf l (inlineWords l vs) i = _ from (low hi).2]
  change (if (flags (highs l vs))[i]? = some true then _ else _) = _ at spec
  rw [flag] at spec
  by_cases z : vs i / 2 ^ l.stub = 0
  · simp [z] at spec ⊢; exact spec
  · have nz : (vs i / 2 ^ l.stub != 0) = true := by simp [z]
    rw [nz] at spec ⊢
    simp only [ite_true] at spec ⊢
    have := congrArg (fun o => o.getD 0) spec
    exact this

theorem tail_fields_ok (l : Layout) (id : Nat) :
    (∀ f ∈ tailFields l id, f.len ≤ 64) ∧ (tailFields l id).Pairwise Field.Apart ∧
      (∀ f ∈ tailFields l id, l.pool ≤ f.pos) := by
  have := pool_ge l
  refine ⟨by simp [tailFields], ?_, by simp [tailFields]; omega⟩
  simp [tailFields, Field.Apart]; omega

theorem read_tail (l : Layout) (id : Nat) (vs : Values) {i : Nat}
    (hi : i < l.counters) :
    (Stored.tail (tailWords l id vs) fun i => vs i / 2 ^ l.stub).read l i = vs i := by
  obtain ⟨small, apart, behind⟩ := tail_fields_ok l id
  have low := read_low l vs (tailFields l id) small apart behind hi
  simp only at low
  have join := stub_join (vs i) l.stub
  simp only [Stored.read, tailWords, low.1, low.2]
  by_cases z : vs i / 2 ^ l.stub = 0
  · rw [z, Nat.mul_zero, Nat.add_zero] at join; simp [z, join]
  · simp [z, join]

/-- Both representations denote the counters they were built from. -/
theorem inline_tail_equiv (l : Layout) (spill : Bool) (id : Nat)
    (vs : Values) {i : Nat} (hi : i < l.counters) : (store l spill id vs).read l i = vs i := by
  unfold store
  split
  · next h => exact read_inline l vs h.2 hi
  · exact read_tail l id vs hi

theorem tail_words_mode (l : Layout) (id : Nat) (hid : id < 2 ^ 32)
    (vs : Values) : (get (tailWords l id vs) 511 1).toNat = 1 ∧
      (get (tailWords l id vs) l.pool 32).toNat = id := by
  obtain ⟨small, apart, behind⟩ := tail_fields_ok l id
  have sm : ∀ f ∈ lowFields l vs ++ tailFields l id, f.len ≤ 64 := fun f hf =>
    (List.mem_append.mp hf).elim (stub_small l vs f) (small f)
  have all : (lowFields l vs ++ tailFields l id).Pairwise Field.Apart :=
    List.pairwise_append.mpr ⟨low_apart l vs, apart, fun a ha b hb => Or.inl (by
      have := (low_bounds l vs a ha).1; have := behind b hb; have := pool_ge l; omega)⟩
  exact ⟨read_written _ sm all ⟨511, 1, 1⟩ (by simp [tailFields]) (by simp) blank,
    read_written _ sm all ⟨l.pool, 32, id⟩ (by simp [tailFields]) hid blank⟩

/-- An inline chunk never looks like one with a tail. -/
theorem inline_words_mode (l : Layout) (vs : Values)
    (fits : (extension l vs).length ≤ l.fragments) :
    (get (inlineWords l vs) 511 1).toNat = 0 := by
  obtain ⟨small, _, _⟩ := pool_fields_ok l (extension l vs)
  have p := pool_ge l
  apply get_eq_zero _ (by omega)
  intro j hj
  rw [inlineWords, padding_zero _ (fun f hf =>
    (List.mem_append.mp hf).elim (stub_small l vs f) (small f)), bit_blank]
  intro f hf
  rcases List.mem_append.mp hf with hf | hf
  · have := (low_bounds l vs f hf).1; omega
  · obtain ⟨m, hm, rfl⟩ := List.mem_map.mp hf
    have := List.mem_range.mp hm
    unfold Layout.fragments at fits
    simp only; omega

/-! ## Arena -/

structure Arena (α : Type) where
  slots : List (Option α)
  free : List Nat

def Arena.look {α} (a : Arena α) (id : Nat) : Option α := (a.slots[id]?).join

def Arena.insert {α} (a : Arena α) (t : α) : Nat × Arena α :=
  match a.free with
  | id :: rest => (id, ⟨a.slots.set id (some t), rest⟩)
  | [] => (a.slots.length, ⟨a.slots ++ [some t], []⟩)

def Arena.remove {α} (a : Arena α) (id : Nat) : Arena α := ⟨a.slots.set id none, id :: a.free⟩

def Arena.Ok {α} (a : Arena α) : Prop :=
  a.free.Nodup ∧ ∀ id, id ∈ a.free ↔ a.slots[id]? = some none

/-- A new tail never shares its index with a live one, and live tails keep
their content. -/
theorem arena_unique {α} {a : Arena α} (ok : a.Ok) (t : α) :
    let (id, b) := a.insert t
    a.look id = none ∧ b.look id = some t ∧ (∀ x, x ≠ id → b.look x = a.look x) ∧ b.Ok := by
  obtain ⟨slots, free⟩ := a
  obtain ⟨nodup, exact_⟩ := ok
  cases free with
  | nil =>
    simp only [Arena.insert, Arena.look, Arena.Ok] at *
    refine ⟨by simp, by simp, ?_, by simp, ?_⟩
    · intro x hx
      by_cases h : x < slots.length
      · rw [List.getElem?_append_left h]
      · rw [List.getElem?_append_right (by omega), List.getElem?_eq_none (by simp; omega),
          List.getElem?_eq_none (by omega)]
    · intro x
      by_cases h : x < slots.length
      · rw [List.getElem?_append_left h]; exact exact_ x
      · rw [List.getElem?_append_right (by omega)]
        by_cases e : x - slots.length = 0 <;> simp [e]
  | cons id rest =>
    simp only [Arena.insert, Arena.look, Arena.Ok] at *
    have here := (exact_ id).mp (by simp)
    have lt : id < slots.length := (List.getElem?_eq_some_iff.mp here).1
    obtain ⟨fresh, nodup⟩ := List.nodup_cons.mp nodup
    refine ⟨by simp [here], by simp [lt], ?_, nodup, ?_⟩
    · intro x hx; rw [List.getElem?_set_ne (Ne.symm hx)]
    · intro x
      by_cases e : x = id
      · subst e; simp [lt, fresh]
      · rw [List.getElem?_set_ne (Ne.symm e), ← exact_ x]; simp [e]

theorem arena_remove {α} {a : Arena α} (ok : a.Ok) {id : Nat} {t : α} (live : a.look id = some t) :
    (a.remove id).look id = none ∧ (∀ x, x ≠ id → (a.remove id).look x = a.look x) ∧
      (a.remove id).Ok := by
  obtain ⟨slots, free⟩ := a
  obtain ⟨nodup, exact_⟩ := ok
  simp only [Arena.remove, Arena.look, Arena.Ok] at *
  have at_id : slots[id]? = some (some t) := by
    cases h : slots[id]? with
    | none => rw [h] at live; simp at live
    | some x => rw [h] at live; simp at live; rw [live]
  have lt : id < slots.length := (List.getElem?_eq_some_iff.mp at_id).1
  refine ⟨by simp [lt], fun x hx => by rw [List.getElem?_set_ne (Ne.symm hx)], ?_, ?_⟩
  · refine List.nodup_cons.mpr ⟨fun h => ?_, nodup⟩
    have := (exact_ id).mp h
    rw [at_id] at this; simp at this
  · intro x
    by_cases e : x = id
    · subst e; simp [lt]
    · rw [List.getElem?_set_ne (Ne.symm e), ← exact_ x]; simp [e]

end Sublime
