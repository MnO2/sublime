import Sublime
/-! Runs the verified definitions on traces written by the Rust tests. The
output has the same format as the Rust dump, so the two can be compared
byte by byte. Input lines:

* `c width depth seed kind first` starts a sketch (kind 0 fixed, 1 sqrt, 2 linear)
* `+ key`, `- key` update it, `?` prints every counter of every level
* `p counters stub index v…` prints the words of a packed chunk -/
open Sublime

def mix (key seed : UInt64) (row : Nat) : Nat :=
  let z := key + seed + UInt64.ofNat (row + 1) * 0x9e3779b97f4a7c15
  let z := (z ^^^ (z >>> 30)) * 0xbf58476d1ce4e5b9
  let z := (z ^^^ (z >>> 27)) * 0x94d049bb133111eb
  (z ^^^ (z >>> 31)).toNat

structure Sketch where
  growth : Growth
  width0 : Nat
  seed : UInt64
  rows : Array State

def Sketch.apply (s : Sketch) (op : Op) : Sketch :=
  let rows := s.rows.mapIdx fun r row =>
    step s.growth s.width0 (fun key => mix (UInt64.ofNat key) s.seed r) row op
  { s with rows }

def join (xs : List String) : String := " ".intercalate xs

def Sketch.dump (s : Sketch) : IO Unit := do
  let some first := s.rows[0]? | return
  IO.println s!"state {first.total} {first.inserted} {first.row.level}"
  for j in List.range (first.row.level + 1) do
    for row in s.rows do
      let levels := row.row.frozen.reverse ++ [row.row.live]
      let cells := levels.getD j #[]
      IO.println (join (cells.toList.map toString))

def packed (counters stub index : Nat) (values : List Nat) : IO Unit := do
  if h : 0 < counters ∧ 0 < stub ∧ stub < 64 ∧ counters * stub + counters ≤ 448 then
    let l : Layout := ⟨counters, stub, h.1, h.2.1, h.2.2.1, h.2.2.2⟩
    let table := values.toArray
    let vs : Values := fun i => table.getD i 0
    let stored := store l false index vs
    let (kind, ws) := match stored with
      | .inline ws => ("inline", ws)
      | .tail ws _ => ("tail", ws)
    -- `ws` is a function that packs the whole chunk on every call.
    let words := ((List.range 8).map ws).toArray
    let saved : Words := fun w => words.getD w 0
    let stored := match stored with
      | .inline _ => Stored.inline saved
      | .tail _ high => Stored.tail saved high
    let back := (List.range counters).all fun i => stored.read l i == vs i
    IO.println s!"{kind} {back} {join (words.toList.map (toString ·.toNat))}"
  else IO.println "invalid layout"

partial def loop (input : IO.FS.Stream) (sketch : Option Sketch) : IO Unit := do
  let line ← input.getLine
  if line.isEmpty then return
  let words := (line.trimAscii.toString.splitOn " ")
  let nums := (words.drop 1).filterMap String.toNat?
  match words.head?, nums with
  | some "c", [w, d, seed, kind, first] =>
    let growth := match kind with
      | 0 => Growth.fixed
      | 1 => Growth.sqrt first
      | _ => Growth.linear first
    loop input (some ⟨growth, w, UInt64.ofNat seed, Array.replicate d (State.empty w)⟩)
  | some "+", [key] => loop input (sketch.map (·.apply (.insert key)))
  | some "-", [key] => loop input (sketch.map (·.apply (.delete key)))
  | some "?", _ => if let some s := sketch then s.dump
                   loop input sketch
  | some "p", c :: s :: id :: vs => packed c s id vs; loop input sketch
  | _, _ => throw (IO.userError s!"bad line {line}")

def main : IO Unit := do loop (← IO.getStdin) none
