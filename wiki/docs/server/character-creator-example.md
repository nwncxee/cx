# Example: Character Creation Screen

!!! info "Good to know first"
    Read [Model Views & Paperdolls](model-views.md) first so you're familiar with `@model:<key>`, `fitzone`, `drag`, and `zoom`.

This walkthrough builds a full MMO-style character creator using **stock NWScript** plus a single batch of model view settings sent when the window opens:

- A full-window 3D character sits behind a column of buttons on the left.
- Clicking `<` / `>` cycles head, hair color, skin color, and race in real time.
- Clicking **Body** or **Head** swaps smoothly between a rotatable full-body shot and a close-up face view.

![A character creation window with the doll behind a column of buttons](../images/charcreate-body.webp)

**Why it takes so little code:** Because a `player` model view tracks the live creature automatically, changing the character with standard NWScript functions (`SetCreatureBodyPart`, `SetColor`, `SetCreatureAppearanceType`) updates the 3D doll on the very next frame — you never need to resend a single policy line after the window opens.

## 1. Define the two views

Send both `body` (full figure with drag and zoom) and `head` (head-and-shoulders close-up via `fitzone`) when the window opens:

```text
model.body.target=player
model.body.size=880x580
model.body.yaw=270
model.body.bg=0.07,0.07,0.10,1
model.body.light=server
model.body.lightcolor=1.5,1.35,1.1
model.body.lightdir=0.4,0.5,0.8
model.body.lightambient=0.3,0.3,0.36
model.body.drag=1
model.body.dragrange=-90,90
model.body.zoom=1,3

model.head.target=player
model.head.size=880x580
model.head.yaw=270
model.head.bg=0.07,0.07,0.10,1
model.head.fitzone=0.75,1
model.head.light=server
model.head.lightcolor=1.5,1.35,1.1
model.head.lightdir=0.4,0.5,0.8
model.head.lightambient=0.3,0.3,0.36
```

## 2. Build the NUI window

Place the model view in a draw list **behind** all other widgets (`NUI_DRAW_LIST_ITEM_ORDER_BEFORE`) and bind its image name to `"view"` so your script can swap between `@model:body` and `@model:head` at any time:

```c
json jDoll = NuiDrawListImage(JsonBool(TRUE), NuiBind("view"), NuiRect(0.0, 0.0, W - 20.0, H - 20.0),
    JsonInt(NUI_ASPECT_STRETCH), JsonInt(NUI_HALIGN_CENTER), JsonInt(NUI_VALIGN_MIDDLE),
    NUI_DRAW_LIST_ITEM_ORDER_BEFORE);
json jRoot = NuiDrawList(Column(), JsonBool(FALSE), JsonArrayInsert(JsonArray(), jDoll));
json jWin = NuiWindow(jRoot, JsonString("Create your character"), NuiRect(190.0, 60.0, W, H),
    JsonBool(FALSE), JsonBool(FALSE), JsonBool(FALSE), JsonBool(FALSE), JsonBool(TRUE));
int nToken = NuiCreate(oPC, jWin, "charcreate");
NuiSetBind(oPC, nToken, "view", JsonString("@model:body"));
```

`Column()` creates the UI buttons on the left: **Head** (`focus_head`), **Body** (`focus_body`), and `<` / `>` pairs for head, hair, skin, and race (`head_prev`/`head_next`, `hair_prev`/`hair_next`, etc.).

## 3. Handle button clicks

Wire one module NUI event script via `SetEventScript(GetModule(), EVENT_SCRIPT_MODULE_ON_NUI_EVENT, "charcreate_nui")`:

```c
// Steps nValue by nStep through 0..nCount-1, wrapping around.
int Cycle(int nValue, int nStep, int nCount)
{
    return (nValue + nStep + nCount) % nCount;
}

void main()
{
    if (NuiGetEventType() != "mouseup") return;
    object oPC = NuiGetEventPlayer();
    int nToken = NuiGetEventWindow();
    string sId = NuiGetEventElement();
    int nStep = GetStringRight(sId, 4) == "next" ? 1 : -1;

    if (sId == "focus_head")
        NuiSetBind(oPC, nToken, "view", JsonString("@model:head"));
    else if (sId == "focus_body")
        NuiSetBind(oPC, nToken, "view", JsonString("@model:body"));
    else if (sId == "head_prev" || sId == "head_next")
        SetCreatureBodyPart(CREATURE_PART_HEAD,
            1 + Cycle(GetCreatureBodyPart(CREATURE_PART_HEAD, oPC) - 1, nStep, 8), oPC);
    else if (sId == "hair_prev" || sId == "hair_next")
        SetColor(oPC, COLOR_CHANNEL_HAIR,
            Cycle(GetColor(oPC, COLOR_CHANNEL_HAIR), nStep * 8, 64));
    else if (sId == "skin_prev" || sId == "skin_next")
        SetColor(oPC, COLOR_CHANNEL_SKIN,
            Cycle(GetColor(oPC, COLOR_CHANNEL_SKIN), nStep * 8, 64));
    else if (sId == "race_prev" || sId == "race_next")
        SetCreatureAppearanceType(oPC, Cycle(GetAppearanceType(oPC), nStep, 7));
}
```

## Result

| After clicking Head `>` | After clicking **Head** (close-up view) |
| --- | --- |
| ![After head >: a hooded head](../images/charcreate-hood.webp) | ![The same window after Head: a close-up of the face](../images/charcreate-head.webp) |

Notes:

- Buttons report `mouseup`, so filter on that event type.
- Cycling `SetCreatureAppearanceType` across rows `0`–`6` walks through the stock player races in `appearance.2da` and rebuilds the doll live.
- Each model key (`body` and `head`) keeps its own framing, lighting, and background, so swapping the `view` bind switches cleanly between them.
- The complete runnable example lives in `tools/live/showcase/` — run it locally with `tools/live/run-live.sh --showcase charcreate`.

Next: learn how to push session-wide settings (like area fog or balance rules) in [Server Settings (NWScript)](server-settings-nwscript.md).
