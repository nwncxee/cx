# Dangly motions

What moves a danglymesh node, and the contract between the pieces that do it: the rig built at load
(`DanglyRig`), the CPU solvers (`vanilla_dangly_run` and `dangly_joints_step` in `cx_core::alloy::sims`) and the
scene-DB wiring (`cx_core::alloy::db::cloths`) that draws a rigged part through the GPU skinning path and a vanilla one through its own vertex range. The design rests on a content census (9,689 danglymesh nodes over the base game and a
large persistent world's haks) that found four populations, each with its own authored motion. One
force law for all of them is what made the previous solve fail: a force in world units moves a 2 cm hair
lock and a 12 m ship rope by amounts 40x apart.

## 1. Principles

1. **The authored rest pose is the equilibrium in still air.** Gravity acts on a plant or a body part only
   through a change of the part's orientation from its authored upright pose; a chain hangs under it along
   the line it was authored on, so it swings as a pendulum about that line and still rests on it.
2. **The authored numbers say what kind of thing a node is, not how far it may move.** Vanilla's
   `displacement` is a clamp sized for a solver whose vertices move independently: a banner authored at
   0.15 m on a 1.9 m drop could swing 7 degrees. A rigged mesh moves as one, so cloth and tall plants are
   bounded by angles instead, and only what would push through a body (hair, body parts, short plants)
   keeps its authored range. The spring frequency and damping are still the node's own.
3. **The air is real.** Wind is a velocity in metres per second with gust fronts the wind carries across
   the area, and it pushes a part as moving air does: by the square of the speed across its faces, the
   faces turning with the part. The same law drags a moving character's cloth and hair back.
4. **The motion is chosen per node from its data, then per object.** No resref or node names.

## 2. Vanilla, exactly (`VanillaDangly`)

The stock solve (`PartDanglyMesh::Animate`, nm 0x49bbb0), in prose. Per part per call:

- `dt` is clamped to `[0.0125, 0.035]`.
- The part's world position and rotation are read. A move of more than 1 unit since the previous call
  copies the rest positions over the dynamic ones (velocity is NOT cleared), stores the pose, and ends.
- A previous rotation whose x, y and z are all zero is seeded with the current pose.
- `wind20 = conj(rot) * GetWindVector(worldPos) * 20` (part-local).
- `d = conj(rot) * prevRot` (quaternion product) and `tLocal = conj(prevRot) * (prevPos - pos)`.
- Per vertex `i` with `c_i > 0` (a vertex with `c_i <= 0` is never written):
  `p = d * (dyn_i + tLocal)`, `v = d * vel_i`,
  `v += (rest_i - p) * c_i * 0.5 * tightness * dt - v * 1.5 * period * dt` (stored),
  `p += v * dt`, then `p += wind20 * displacement * (1 - c_i/255)` -- inside the stored state, so wind acts
  as a drift the spring and damping answer, not as a display offset.
  If any axis of `p - rest_i` is beyond `±1e10` the vertex is reset to rest; otherwise each axis is clamped
  to `rest_i ± displacement * (1 - c_i/255)` (velocity untouched).
- The pose is stored as the previous pose.

CX runs that step at a fixed `H = 1/60` s -- what a 60 fps machine shows -- through an accumulator (at most 4
steps a frame) and draws the state interpolated between the last two steps, so the look does not change
with frame rate. This is the fallback for every part the other motions decline, and the reference they are
graded against.

## 3. Per-node data (`DanglyRig`, built once per `NodeDef` at load, immutable, shared)

- **Mobility** `m_i = (c_i <= 0 || c_i >= 255) ? 0 : 1 - c_i/255`. Content uses constraint 0 as the anchor
  (two thirds of every vegetation card's vertices), so 0 and 255 both pin.
- **Moving set** = vertices with `m_i > 0`; `c̄` = their mean constraint; `cap_i = displacement * m_i`.
- **Frequency and damping** of vanilla's spring: `ω = sqrt(0.5 * c̄ * tightness)` rad/s,
  `ζ = 1.5 * period / (2ω)`. `c̄ * tightness` is floored at 0.5 (`ω >= 0.5` rad/s), so a node authored with
  no spring at all still returns to rest; `ω` is capped at 120 rad/s and `ζ` so that `2ζωh <= 0.5` at the
  joint solver's 1/120 s substep -- the stability ceilings of an explicit step.
- **Class**: `corr` = Pearson correlation of `m_i` with node-local `z` over all vertices (0 when undefined).
  `corr > 0.5` -> **Sway** (free at the top: vegetation); else `ζ > 0.15` -> **Jiggle** (body parts,
  creature appendages); else **Swing** (cloth, rigging). No moving vertex -> **Static**. A Swing whose moving
  set sits on its own anchor plane has no length to chain down and is rigged as Jiggle. On the census this
  matches the name families 92% (vegetation), 97% (body parts), 82% (creatures), 83% (cloth), 93% (rigging).
- **Joints and skin weights** for Jiggle and Swing (section 5), and per-joint drag tensors.
- **Bone shape and limits.** Jiggle, and a Sway whose `|C - P|` is under 0.25, translate and keep the cage
  `cage * cap_j`. A taller Sway bends about `P` within 40 degrees; a Swing segment turns within 80. A part a
  creature wears (its object, or one up its attach chain, is a creature) keeps the cage on top of its cone: clothing
  authors a few centimetres of give, and a free pendulum on a walking body throws it half a metre. The exception
  is a **strand**: a Swing authored with displacement 0.1 or more (worn clothing ships 0.02-0.05; long hair,
  braids and tails 0.1-0.5). Worn, a strand swings as section 5c says; placed, it is any other Swing.
  One that is 0.5 m wide or more keeps how its cloth lies about its joints as well, for section 5c's sheets.
- **Air response** `K` per metre: cloth 1 (times `min(1, W / 0.5)`: a narrower strip is cord, heavy for its
  area), foliage 0.4, a body part 0.1.

## 4. Choosing the motion at run time

`motion = class`. A kind whose knob is off (`dangly.sway`, `dangly.swing`, `dangly.jiggle`),
`dangly.motion = vanilla` (labelled *stock*), a node with no rig, or a part the skinning path cannot take
(`renderer.ownskin` off at start-up, no skinned arena range, no bone range -- the last two counted and said
once) runs `VanillaDangly`. Static parts are drawn at rest and cost nothing, and with `dangly.enabled` off
every dangly part is drawn at rest.

A part whose animation holds its node, or a node above it, off the rest pose also runs `VanillaDangly`.
Off the rest pose means turned more than a degree or moved more than a centimetre. The object's root
node does not count, and neither does a part a creature wears. This is what keeps a curtain door's flaps
parted while it stands open. The part goes back to its own class once the pose has held its rest for
half a second and every vertex hangs within 5 mm of its rest position. At the switch, the stock solve
starts from the rig's last shape, and whatever lies past the stock clamp fades out over a quarter second.

## 4a. Drawing a rigged part

Every rigged motion is drawn as a skinned part: the rig's `SkinDef` gives the node's mesh the skinned
lanes (one shared range per node, since the weights depend only on the rest mesh), the part's recipe is
flagged skinned as well as dangly, and each frame the solver's bones are written, node space and
`Store()`-form, into a bone range of their own. The shader's bone base is an index into one flat palette,
so small rigs share a 64-bone slot. Normals, tangents, motion vectors (the previous palette) and every
depth, shadow and highlight stage then follow from the existing skinning path. A rigged part counts as a
moving shadow caster only on frames its bones moved (`NoteDanglyMoved`), not on every frame the way a
creature's skin does, and a settled part publishes nothing.

## 5. Joints (`DanglyJoints`: one solver for Sway, Jiggle and Swing)

**Rig.** Anchors = vertices with `m_i = 0`; when there are none, the lowest-mobility tenth. `P` = anchor
centroid, `C` = mobility-weighted centroid of the moving set, hang axis `u = normalize(C - P)`.

- **Jiggle**: one segment from `P` to `C`, no length constraint, its bone a pure translation as Sway's is:
  vanilla only ever translates a vertex, and turning the moving set about `P` amplifies a tip offset by
  `|C - P|`, which on a head (whose hair centroid sits a few cm from its anchors') reads as snapping.
  Vertex weight on the segment bone `w_i = min(1, m_i / m90)` (`m90` = 90th-percentile mobility), the rest
  on the root (the part itself).
- **Swing**: the moving set's extent along `u` is the length `L`; across `u` (its principal axis) the width
  `W`. `K = clamp(round(2W / L), 1, 4)` columns, `J = clamp(round(L / 0.35 m), 2, 6)` segments each; joint
  `(k, j)` at the column's centre line, `j * L / J` down the axis from the anchor plane; joint 0 of every
  column is kinematic. A vertex's chain coordinate `s` (in segments) gives hat weights
  `max(0, 1 - |s - (j + 0.5)|)` over its two nearest segment bones, normalised over them (a vertex at a chain
  end belongs wholly to the end segment), blended across its two nearest columns by lateral distance, then
  mixed with the root by `smoothstep(0, m90, m_i)`; at most 4 influences, normalised.
- **Drag tensor** per joint: `N_j = Σ A_f n_f n_fᵀ / Σ A_f` over the faces whose centroid it owns
  (eigenvalues in [0, 1]: 1 = broadside, 0 = edge-on).

**Step.** World space, semi-implicit Euler, substeps of at most 1/120 s, the targets travelling from last
frame's pose to this one's across them (held still and jumped once a frame, a joint on a steadily moving
part would chase a staircase and never settle). Per moving joint `x` (velocity `v`, rest-pose world target
`T`, the target's velocity `vT`, air velocity `w` at `T`):

    a = ω² (T - x)                       Sway and Jiggle only: the node's own spring
      - 2ζω (v - vT)                     the node's own damping
      - 2 (v - v_parent)                 Swing only: the chain's own friction, per second
      + g * tilt * (down_world - R_part down_model)      gravity relative to the authored pose
      + g * R_part u                     Swing only: the chain hangs along its authored line
      + K * windgain * |N'_j (w - v)| N'_j (w - v)        moving air on the faces

`N'_j` is the joint's drag tensor turned with its segment (the shortest arc from the rest segment to the
current one), so a banner that lifts edge-on to the wind catches less of it and settles where
`K U² cos² θ = g sin θ`. The chain's friction is what the top-down sweep needs: moving only the child, it
pumps energy into the chain's sideways modes, and an edge-on strip with no air across it flails; damping
each joint against its parent drains those modes and hardly touches the whole chain's swing. After each substep: Swing's constraints (every segment turned back inside its cone
and set to its rest length, one top-down sweep; neighbouring columns to their rest spacing at half
strength; the walls of section 5b; two iterations), a bending Sway's cone, or the cage -- and the cage after
either limit on a worn part; then each joint's velocity is taken from
where they left it, so a joint on a limit stops instead of storing the motion it was refused. A part that
moved more than 1 unit in a frame resets to its rest pose. Bone matrices (node space, System.Numerics
row-vector, mapping a rest vertex to its current place): a turning bone is the shortest-arc rotation from
the rest segment to the current one about the rest root, translated onto the current root; a translating
one is the pure translation of its joint.

## 5a. The air (`DanglyAir`)

The mean wind is the area's base wind at 3.5 m/s per unit (an area set to weak wind blows 1, strong 2,
along the engine's fixed diagonal), raised to `dangly.breeze` units outdoors; a breeze with no area
direction turns slowly (0.05 rad/s). Gust fronts are three sines of the distance down the wind *less
the distance the wind has carried them*, 30, 13 and 6 m apart, swinging the speed by ±60%, so a gust
crosses a field as a wave at the wind's own speed. Turbulence is three plane waves per axis from 0.4 to
2.2 Hz, 35% of the gusting speed, so neighbouring cards do not move as one. The engine's point sources
(a moving creature, a detonation) add 6 m/s per unit, sampled at the part's origin as the stock solve
samples. The engine's per-sample yaw and pitch deviation -- radians fed to `sincos` unhalved, which turns
the stock wind several times a second -- is the stock solve's alone.

**Settled.** When no moving joint is further than 1e-4 (node units) from where its bones were last
published, and none moves faster than 1e-3 relative to the part, the part publishes nothing (no palette
upload, the caster cache may keep it). Measured against the last publish, not last frame, so a slow creep
is still published once it adds up; measured in the part's own frame, so a cloak carried by a steadily
walking creature settles, and a part leaning still in a steady wind is settled. A publishing frame reports
its largest node-space joint move to the shadow-caster verdict, which `dangly.still` thresholds.

## 5b. Walls (`cloths::walls`, `cloths::near`)

A Swing part keeps clear of the static geometry it hangs beside, read from what the scene draws: every visible
model's drawn trimesh in the part's scene (tiles as merged and drawn, placeables static or not) at its placed
pose. Never a creature or anything it wears or holds, anything riding another object, a door, an effect, or
another dangly mesh: those move, and a snapshot of them would be a ghost.

- **When.** A part gathers its faces once it has held its pose for 0.5 s, and again every 10 s so a placeable
  that arrives or goes later is seen; no gather starts once 0.5 ms of gathering has been spent in the current
  1/60 s of wall clock. The frame its pose changes it drops them and waits again, so a cloak on a creature
  never collides and a banner on a tile or a placeable always does. A gather walks the faces of each mesh whose
  box it reaches, in the order the mesh has them. Of a large mesh it keeps the box of each face in six bytes and
  looks at the faces whose boxes it reaches only; that changes the cost and no face.
- **Gather.** A moving joint's reach is a sphere about its column's pinned root, as wide as the chain to it.
  A face (front counter-clockwise) is kept for the joint when it is in that reach and the joint rests in front
  of it -- so a face the cloth hangs behind, the back of the wall it hangs on included, is never a wall for it.
  The joint keeps its rest distance from the face less the room its nearest vertex had beyond a 1 cm skin: that
  vertex stops 1 cm from the face, or where it was authored if nearer. A vertex resting more than 2 cm behind
  the face was authored inside it (a strand whose far edge is sunk in its wall) and does not count. At most 64
  faces and 256 joint-face pairs a part, the nearest kept.
- **Solve.** After each constraint iteration of every substep, a joint the substep carried from in front of a
  face's clearance to behind it, crossing inside the face (2 cm slack at its edges, so a seam is not a gap), is
  put back on the clearance along the face normal, and its slide along the face is cut by half the push
  (friction). A joint already behind at the substep's start came round an edge and is left there. Its velocity
  is then taken from where it was left, so the contact is inelastic and a banner the wind presses to its wall
  settles there.

## 5c. Worn strands (`cloths::body`)

A strand a creature wears is a pendulum reined in by what hair has and a free chain lacks: a shape spring back
to its authored hang (3 rad/s at `dangly.strand` 1, divided by the knob), damping of 2.5/s on its motion
relative to the wearer, and a 60 degree cone in place of 80. It is not caged. `dangly.strand` 0 holds strands
like clothing.

- **Body.** Every frame, each visible Mesh or Dangly part of the wearer and of the pieces grafted onto it (three
  levels), the strand's own object excepted, offers its own-space box: the capsule along the box's longest
  axis, its radius the thinnest half-width, is the limb. A part under 4 cm radius (fingers, eyes, buckles) or
  over 1.5 long (a weapon, an effect) is none. At most 32 capsules, the rest counted. A wearer of rigid parts
  alone has these and no others.
- **A skin** (`cx_core::alloy::db::cloths::strands`) has no such box: its parts are where the bones are. So a wearer
  with a skinned part has two things besides, under the same limits. For each limb of the skeleton that no
  rigid part of his own stands for, that limb as the cloak of section 5d has it (`db::steps::limbs`, one table for both).
  And for each bone of the skin, the box of the vertices that it moves more than any other bone does, worked
  out once when the model is read (`db::skins::boxes`) and carried by the bone from then on, which is how a
  robe's skirt is as wide as it is. A skin that mostly hangs on cloak bones, which the game's own cloaks are, and the
  cape of a robe are in nobody's way.
- **Solve.** After each substep's constraints, a moving joint inside a capsule's radius plus 3 cm is put back on
  that surface, along the line from the axis. A capsule the joint's own rest place is inside -- the scalp the
  hair grows from -- does not hold it. Joints only: a segment can still cut a limb between two joints.
- **A sheet** (`cx_core::alloy::sims::sheet`) is a strand at least 0.5 m wide whose nearest named bone is the neck,
  the trunk or a cloak's: a danglymesh cloak. Width alone does not tell it from hair: of 4229 strands in players'
  haks, cloaks are 0.53 m (a halfling's) to 1.7 m wide, and some hair (0.65 m), hat feathers (0.9 m) and tails (0.85
  m) are as wide, but those hang on the head and the pelvis, and go by their joints as before. A metre of cloth has
  one chain of joints, and a leg comes through half a metre beside it. So for a sheet the joints are not tested. Each
  limb is tested, segment by segment, against the line down the cloth that lies over the part of it beside that
  segment (by its middle, a hem that swung to the side went by a leg half a metre further down), where the cloth hangs
  now and as far before or behind the joints as it was modelled there (a 7 by 7 table of depths, built with the rig).
  What is in the way moves the two joints of that segment by their shares, the legs to the back and anything else to
  the side the cloth is on at rest; what was inside already comes out at 0.6 m/s. The chains are then made as long as
  they were within the same push: left to the next substep, that was speed, and a cloak on somebody who stood still
  shook at 4 m/s. The segment under the collar is held by legs only.
- **Measured** outside the game, with four danglymesh cloaks (two of them with the pinned hem corners freed) on the game's own
  man and woman as skins, in wind from four sides; share of frames with the cloth more than 1 cm in the limb, and the deepest:

  | | nothing in the way (before) | joints only | sheet |
  | --- | --- | --- | --- |
  | calm: standing, walking, running | 0 | 0 | 0 |
  | 4 m/s, pelvis | 0.2%, 51 mm | 0 | 0 |
  | 4 m/s, thighs | 0.7%, 182 mm | 0.2%, 97 mm | 0 |
  | 4 m/s, shins | 3.6%, 55 mm | 3.0%, 55 mm | 0, 14 mm |
  | 7 m/s, pelvis | 4.7%, 80 mm | 2.0%, 72 mm | 0 |
  | 7 m/s, thighs | 8.3%, 201 mm | 4.7%, 196 mm | 0.1%, 20 mm |
  | 7 m/s, shins | 12.4%, 54 mm | 10.9%, 56 mm | 4.3%, 55 mm |

- **Cost**, in release on one core of a desktop, for 1, 20 and 60 wearers of a skin and a danglymesh cloak whose bodies move
  in every frame: what is in the way, 1.3, 27 and 84 µs; the solver with the sheet, 9, 180 and 530 µs a frame (joints
  only 6, 110 and 340; with nothing in the way 4, 74 and 220). The walk over the wearer's parts, which is as it
  was, is not in these. A wearer who did not move costs the solver alone. All of this was measured before the cloth's step moved
  to Rust and the solver's roots and sines got faster; not measured since.
- **Period line.** `| strands: N part(s)/frame, C body capsule(s) each`, where a skin's limbs and boxes count as any other
  capsule does, `(K cached)` of those whose wearer did not move, and any parts past the cap.

## 5d. Cloaks that swing (`cx_core::alloy::sims::cloak`, `db::steps::cloaks`)

A stock cloak is no dangly part. It is a skinned object of its own on its wearer's root, which plays his animations, and it hangs by three chains
of four bones (`cl1_g`..`cl4_g`, `cm`, `cr`) under `cloak_g`. With `dangly.cloak` on, those twelve bones swing instead. Off, nothing of this runs.

- **Which.** A skinned object that hangs on another, whose model has all twelve bones and `cloak_g`, on a wearer whose model has thighs, shins, feet,
  pelvis, neck and both arms. Any other cloak (fewer chains, a danglymesh, a stub) keeps what it has.
- **Order.** After the animations and the pose layer, the cloak is composed as the animation has it; the solve starts from there and writes each
  bone's turn under its parent. Before the next animation runs, the animation's own turns are put back, for a fade begins from what the parts have.
- **Joints.** Fifteen: each chain's first is pinned to `cloak_g`, the last is the hem, 0.92 of the last bone's length below it. Bones keep the
  animation's lengths, so nothing depends on the size of the body.
- **Forces.** Gravity; air drag of 0.32·v² across the cloth and 0.35·v along it, with the area's wind at 0.5 (the body shelters it) and its gusts at
  0.7; a spring to the animated place that weakens from the shoulder (24/s²) to the hem (4/s²), and one of 90/s² that holds back a hem more than
  0.08 m to the front of it: wind from behind lays a cloak against the legs and does not wrap it around them. Where the animation hangs within 25
  degrees of straight down, gravity's share across the bone is taken as what holds that pose, so whoever stands has the stock drape exactly; from 45
  degrees on all of it counts.
- **Carrying.** The cloth goes along with 0.65 of its wearer's way and 0.5 of his turn without being pulled, for the reason in section 1: a free
  pendulum on a walking body throws its hem half a metre. The air still meets the cloth at his full speed.
- **The animation, calmed.** What the springs and the limits go by is the animation low-passed over 0.18 s: a blow's own keys whip the hem about at
  25 m/s, and heavy cloth does not follow that.
- **Limits.** Cones of 30, 45, 55 and 60 degrees about the animated bones; neighbouring chains stay between 0.55 and 1.12 of their animated
  distance; the hem stays over the plane of the wearer's feet; substeps of 1/90 s.
- **Body.** Capsules from bone to bone of the wearer's **skeleton**, as a robe hides the meshes (`db::steps::limbs`): thighs 0.22 of their length
  thick to each side, shins, upper arms and forearms 0.16, the torso from pelvis to neck 0.28, and the hips from one thigh's root to the other's
  0.95: the game's own bodies go back 0.66 to 0.96 of that, the most on women of the large build, whose skeleton is the small one's. Forearms go
  on past the wrist for the hands, on whoever has hands. The tests are segment against capsule, for the three chains, for the lines midway between
  them and for the cloth's two edges, which go on past the outer chains. Legs always win, and push to the back. Torso and arms give way to where
  the animation itself puts the cloth. Hips give way only by the 25 mm of room that is kept around every limb, for the animation has the cloak in
  the seat of some outfits whoever wears them; with that room as well, cloaks that never touched the hips hung 50 mm further back.
- **No leaps.** What came into a limb in this step is taken out at once. What was in it before comes out at 0.6 m/s, all the lines of the cloth
  and both passes together, and a limb hands on no more than its own speed. Without these two, cloth that slid around the front of a leg was
  thrown behind it at over 10 m/s, in a steady wind of 4 m/s.
- **Bones.** Each turns by the way the cloth goes and by what lies across it, from the chain on its left to that on its right.
- **Back to the animation.** By how high `cloak_g` is over the feet, as a share of the cloak's length: all swing from 0.82 up, none at 0.72 and under.
  In the stock animations whoever stands, walks or fights is at 0.76 and over but for the lowest point of a lunge, and whoever sits, kneels or lies
  is at 0.71 and under, so no list of names is needed and a module's own animations count too. Over 1.15 to 1.35 (riding, flying) it fades out as
  well. A change takes 0.3 s. A wearer stepped every fourth walk or less (section 4's far bands) has the animation, and one who moved over a metre
  in a step begins anew.
- **Period line.** `| N cloak(s)/frame swing`.

Not in it: walls, the push of others who walk by, and spell impulses.

## 6. Sway

A one-joint rig with the tip at the moving set's mobility-weighted centroid. A card tall enough to bend
turns about its anchors, so it keeps its length at any lean, and a gust front bends a field of them in
turn; it overshoots and rings at its authored frequency when a creature walks through it, and costs one
joint a frame.

## 7. Knobs (`dangly` group)

| key | kind | default | meaning |
|---|---|---|---|
| `dangly.enabled` | master | on | off: every dangly part is drawn at rest |
| `dangly.motion` | `auto` / `vanilla` (labelled automatic / stock) | `auto` | stock moves every part the stock way |
| `dangly.sway`, `dangly.swing`, `dangly.jiggle` | toggle, ChatOnly | on | off runs that kind the stock way |
| `dangly.collide` | toggle, ChatOnly | on | off: hanging cloth swings through the walls and floors beside it |
| `dangly.windgain` | 0–3 · 1 | ×`K`: how hard moving air pushes a part, the wind and the owner's own motion alike |
| `dangly.tilt` | 0–1 · 1 | how fully a tipped part falls toward the ground |
| `dangly.breeze` | 0–2 · 0.5 | the least wind an outdoor area blows, in area units (automatic motion only) |
| `dangly.cage` | 0.5–4 · 1.5 | ×the authored excursion limit of a translating rig, or of any rig a creature wears that is no strand (automatic motion only) |
| `dangly.strand` | 0–2 · 1 | how freely a worn strand swings: its shape spring is 3 rad/s ÷ this; 0 holds it like clothing |
| `dangly.cloak` | toggle | off | on: cloaks swing (section 5d) instead of playing the animations made for them |
| `dangly.still` | as before | |

Every force knob of the per-vertex integrator this replaces is retired -- the gravity, wind, turbulence,
variation, body-proxy and solver-rate keys, and the worker-thread toggle that never dispatched anything.
