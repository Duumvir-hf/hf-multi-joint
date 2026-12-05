# hf_multi_joint — engine findings

Two independent edits, one for mounting and one for power.
The power edit is an in-place instruction write; the mount edit is a function-entry detour.
Addresses are image base `0x140000000`; the mod stores RVAs.

## 1. The slot model

A `Body` has a vector of `Slot` objects at `+0x350..+0x358` (1.163) / `+0x340..+0x348` (1.151).
A `Slot` is a 0xc0-byte `NamedLinkRecord`:

| offset | field |
|---|---|
| `+0x48` | `m_position` |
| `+0x50` | occupant link; node at `+0x58` (the body in that slot) |
| `+0x68` | master link; node at `+0x70` (the body that owns the slot) |
| `+0x84` | `is_master` |
| `+0x85` | `is_slave` |
| `+0xb8` | `m_type`, a bitmask of connection profiles |

`Editor_CreateSlotEntry 0x14001bca0` creates one and ORs its `m_type` into the owner body's `m_slot_type` at `+0x368`.
The saved ship files show that a connection is stored on both sides: each body's slot points at the other body through `+0x58`/`m_block.id`.
This is also the graph the power walk follows.

Vanilla slot types, read from `parts.seria` and the saved designs:

| type | use |
|---|---|
| `5` | rigid edge connection (hull modules, armour, fuel, bridge) |
| `1097` | rigid interior slot (generator, quarters, FSS, ammo, missiles) |
| `1105` | rigid interior variant |
| `1609` | rigid interior variant on 2x2/2x4 blocks |
| `2003` | **joint** slot on 1x1/2x1/2x2 blocks |
| `2019` | **joint** slot on the 4x4 block |
| `274` / `282` | joint slots for legs |

Every vanilla hull block has exactly one `2003` (or `2019`) slot.
A 2x2 ferma has one `2003` at the centre and four `1609` at the inner corners.

## 2. Mounting a joint body

`Body_TryAttachBodies 0x1402dbb20` (1.163; the same function exists in 1.151 under the shifted layout) takes two `Slot*` and:

1. requires the second slot to be free (`+0x58 == 0`) and `Body_IsMountedOrPaired(slot) == 0`;
2. requires `(slotA.m_type & slotB.m_type) != 0`;
3. chooses the connection mode from the mask bits:
   * bit `0x2` clear in either mask -> weld into a `Frame`;
   * both masks with bit `0x2` and bit `0x80` in the low byte -> a revolute `Joint` (`Joint_ConstructorWithNodes`, motor on);
   * both masks with bit `0x100` -> the double-joint path used by legs;
4. at the end, links both slots to the opposite body (`SetLink(slot+0x50)`) and stores the intersected mask at `slot+0x80`.

`Body_AttachJoint 0x14027fb50` appends every joint to the body's list at `+0x110` and creates its Box2D joint when the body is `GlobalNode_`.
There is no one-joint cap there.

### The rejection

`Body_IsMountedOrPaired 0x1402dd230` (1.163) / `0x1402b1d80` (1.151), exact code:

```text
CMP qword [RCX+0x58], 0
JNZ return_1
RAX = [RCX+0xb8]
TEST AL, 0x40
JZ return_0
R8 = [RCX+0x70]                 ; the slot's owner body
if (RAX & 0x180) {
    for each slot S in R8->slots:
        if (S->m_type & 0x40) && (S->+0x58 != 0) return 1
    return 0
} else {
    for each slot S in R8->slots:
        if (S->m_type & 0x180) && (S->+0x58 != 0) return 1
    return 0
}
```

A `2003` mask has both `0x40` and `0x180`, so the first branch runs.
The question "is **this** slot free?" is answered by scanning **all** slots of the same host.
Once one `2003` slot is occupied, every other `2003` slot of that block reports "mounted".
Rigid type `5` has no `0x40` bit, which is why rigid parts mount without this limit.

The callers all pass a `Slot*`: `Body_TryAttachBodies`, `Body_TryPairWith`, `Body_LinkAdjacentParts`, `Editor_MergeBodiesAtCursor`, `Frame_FindSnapCandidates`, `Frame_CollectEdgeBodies`, `Frame_BuildLinkList`, `Hud_DrawSlotPinsForChildren` and `Body_CheckAllPartsWithinRange`.

The scans do answer a useful question, but they conflate two different ones.
The rule that should remain is **cross-class exclusion**:

* a joint body inside a block blocks that block's rigid interior slots (`1097` / `1609` / `1105`), so no fuel inside an engine;
* a rigid interior part blocks that block's joint slots (`2003` / `2019`).

The rule that must go is **same-class exclusion**: one joint slot must not block another joint slot.
Slots without `0x40` (type `5` edges, legs `274` / `282`) are never blocked by a sibling and continue to behave that way.

### Entry detour

The function is replaced by a function-entry detour: the five-byte `CMP qword [RCX+0x58], 0` at `0x1402dd230` (1.163) / `0x1402b1d80` (1.151) becomes a jump to a trampoline that calls a Rust callback and returns its bool in `AL`.
A function entry has `RSP` 8 mod 16, so the trampoline does `SUB RSP,8` around the call and `ADD RSP,8` before `RET`.

The callback reproduces the important part of the original:

```text
if slot+0x58 != 0: return 1
mask = slot+0xb8
if mask & 0x40 == 0: return 0
host = slot+0x70
for each occupied sibling S in host.slots:
    if mask & 0x180 != 0:
        # joint slot: only a rigid interior part blocks it
        if (S.mask & 0x40) && (S.mask & 0x180 == 0): return 1
    else:
        # rigid interior slot: a joint part blocks it
        if S.mask & 0x180 != 0: return 1
return 0
```

The host slot vector begins at Body `+0x350` (1.163) / `+0x340` (1.151); the callback is given that offset by the build detector.
The other Slot fields are the same in both builds: occupant node `+0x58`, owner body `+0x70`, mask `+0xb8`.

The `0x180` test on the rigid side also catches a leg slot (`282` has bit `0x100`), which is the vanilla behaviour for a hardpoint that already carries a leg.
The joint side requires `0x40`, which a leg slot lacks, so a leg does not block a joint slot.

## 3. Power

`Creature_CalculateStats` (1.163 `0x14007fcf0`, 1.151 `0x14007b3b0`) builds a set of grid-connected parts:

1. every part is marked `+0x814 = 0` (1.151 `+0x804`), except a part whose `Stats.m_category` is exactly `0x800` (generator/quarters), which is marked `1` and queued;
2. a worklist walk follows each marked part's slot vector and marks the occupant at `slot+0x58`, skipping category `1` (fuel) and `2` (armour).

`Creature_AccumulatePartStats` (1.163 `0x140071380`) adds a part to `creature.powerConsumers` and to `m_tele_power_need` only when `+0x814 != 0`.
`Creature_CalculateStats` then writes `+0x818 = min(1, m_tele_power_real / m_tele_power_need)` for every consumer with `+0x80c != 0`, `+0x814 != 0` and `+0x844 == 0`.

`m_tele_power_real` is the sum of each part's `+0x81c`.
`Part_Tick` writes `+0x81c = Stats.m_mdl_power` for a generator with fuel need and `+0x80c != 0`, so supply does not depend on where the generator sits.

A part the slot walk misses is not in the consumer list, so it keeps its initial `+0x818` (no power).
The walk is also why a generator outside a ferma was reported as not supplying: its consumers were not reached.
Note that `Body_TryAttachBodies` tests only the second (part-side) slot's `+0x58`; it does not test the host slot's occupant.
A host slot reused for a second part overwrites that slot's link, so the first part's own slot still points at the block while the block's slot points at the second part, and the walk from the generator reaches only the second part.
The per-slot `Body_IsMountedOrPaired` answer is what makes the editor and the merge pass choose a *free* host slot instead of reusing one.

### Edit

1.163 `0x140080086`:

```text
C6 83 14 08 00 00 00   MOV byte [RBX + 0x814], 0
```

1.151 `0x14007b8f6`:

```text
C6 83 04 08 00 00 00   MOV byte [RBX + 0x804], 0
```

Only the final immediate byte changes to `01`, so every part is marked connected.
The `0x800` seed path still marks generators, so the queue is consistent; the walk simply finds every occupant already marked.
Demand and supply now include the whole attached ship, which is the set `creature.parts` contains.

The flag has exactly three users in both builds (`Body_InitDefaultFields`, the accumulator and this reset), so no other system reads it.
`creature.parts` is rebuilt from the creature subtree, so a torn-off part leaves the list and is not powered.

## 4. Build detection

The two builds place `Body_IsMountedOrPaired` at different addresses, and its first 41 bytes are identical.
The only version difference in the function is the slot vector offset:

* 1.163: `MOV RAX, [R8 + 0x350]` at entry + 41, bytes `50 03 00 00`;
* 1.151: `MOV RAX, [R8 + 0x340]` at entry + 41, bytes `40 03 00 00`.

The mod reads the 11-byte entry (`CMP [RCX+0x58],0` / `JNZ +0x9c`) and that 4-byte field at both candidate entries.
Whichever pair matches is the running build; a repacked executable that reports `Unknown` is still identified this way.
Nothing is patched when neither matches.

## 5. Test recipe

1. Back up `Libraries/parts.seria` and use a fresh profile or a throwaway install.
2. Add a second `m_type=2003` slot with a distinct `m_position` to `MDL_FERMA2X2_01` (or any block), with `m_master.id` equal to that block's `m_id`.
3. Start the ship editor and place a **new** 2x2 ferma from the palette, so the new slot is copied into the design.
4. Mount a gun or engine at the centre (the original slot) and another at the new position.
5. Save and test in battle. Both parts should exist as separate bodies and both should be powered (`+0x818 != 0`, guns fire, engines thrust).
6. For the generator case: build a generator on a block that is not a ferma interior slot (for example on an armour plate) and check the ship's power consumers still get power.

The mod's log (`Modloader` log window) prints the detected build and the two applied edits once.
`multi_joint.json` can turn either edit off to isolate a report.
