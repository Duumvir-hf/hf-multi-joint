# hf-multi-joint

HighFleet (Steam 1.163 and Steam 1.151) mod that lets a single hull block carry several gimballed parts.

A gimballed part is an engine, gun or leg: a part with its own physics body and a revolute joint.
Vanilla hull blocks have exactly one slot that accepts them.
If you add more of those slots to a block in `Libraries/parts.seria`, two things go wrong:

* the first gimballed part consumes every other joint slot of that block, so the second part cannot be mounted;
* a second part that does get mounted is left out of the power grid, so it has no electricity even when the ship has a generator.

This mod removes both limits, so every joint slot a block has can hold its own part and every attached part draws power.
It also lets a generator supply the grid when it is not mounted inside a ferma.

Both game versions are supported by one DLL; it recognises the running build from the game code.

## Install

Requires logdot's [Highfleet Modloader](https://github.com/logdot/Highfleet-Modloader).

Copy `Modloader/mods/hf_multi_joint.dll` into the game's `Modloader/mods` folder.
Copy `Modloader/config/multi_joint.json` into `Modloader/config` on first install; the mod creates it with defaults if it is missing.

No other mod is required.

## Configuration

`Modloader/config/multi_joint.json`:

| key | default | meaning |
|---|---|---|
| `multiple_joint_slots` | `true` | Every free joint slot of a block may hold its own gimballed part. |
| `power_ignores_slot_path` | `true` | Every attached part counts as connected to the power grid, so a second joint body or an outside generator is supplied. |
| `verbose_logging` | `false` | Log the detected build and every applied edit. |

Set both feature keys to `false` to leave the game untouched.
Unknown keys are named in the log instead of being ignored silently.

## Adding more joint slots

The engine still needs a slot to mount into, so the extra slots live in the block's `m_slots` list in `Libraries/parts.seria`.
A joint slot is the one with `m_type=2003` (small blocks) or `m_type=2019` (4x4 blocks), next to the rigid `m_type=5`, `1097` and `1609` slots.

Copy the existing joint slot of a block and give the copy its own `m_position`:

```
m_slots=2147483651
{
m_classname=Slot
m_code=2147483651
m_master.id=<the block's own m_id>
m_type=2003
is_slave=false
m_position.x=1.78571
m_position.y=0
}
```

* `m_master.id` must be the block body's own `m_id` from the same prototype.
* The position is the point the gimballed part sits on.
  The editor pairs two slots only when their world positions are within one game unit, so give each extra joint slot a distinct point.
* `parts.seria` edits are copied into a ship when a block is placed.
  Ships built before the edit keep their old slot list, so place a fresh block from the palette (or rebuild the design) after changing the prototype.
  This is the same behaviour as any other `parts.seria` change.
* A block's `m_slot_type` is the OR of its slot types; adding another `2003` slot does not change it.

## How it works

The game has two checks that assume one joint per block.
`Body_IsMountedOrPaired` reports a free joint slot as taken when any other joint slot of the same block is occupied, and the power pass only supplies parts it can reach through the slot graph.
The mod corrects the first check to judge each slot on its own while keeping the vanilla cross-class rules: a joint body still blocks that block's rigid interior slots (no fuel inside an engine), and a rigid interior part still blocks its joint slots.
It also marks every attached part as connected to the power grid.
Both edits are made at startup and are visible in the Modloader log.

## Notes

* The mod is engine-only; it does not edit `parts.seria` or any other game file.
* The power fix applies to AI ships as well, because they use the same statistics code.
* If another mod has already changed one of the two edited instructions, that edit is skipped and reported in the log instead of overwriting the other mod.
* Do not post this mod to other sites without the author's permission.
