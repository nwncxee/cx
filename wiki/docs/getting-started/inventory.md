# Inventory Window

CX's inventory window replaces the game's own. Turn it on under **`/settings` → Interface → Inventory** (`inventory.enabled`). It opens with the same key and holds the same items in the same places, and an open container is attached to its side.

## Moving many items at once

You can move a whole page, or part of one, between your backpack, your bags and an open chest. Every item keeps its place in the layout, so a bag you packed by hand looks the same in the chest, and the same again when you take it back.

Pick up the items in one of three ways:

| To pick up | Do this |
| --- | --- |
| Everything on a page | Press **Move page**, in the backpack's bottom bar or a container's title bar |
| Some of a page | Drag a box around the items, starting on an empty cell. Then click or drag one of them |
| Everything in a closed bag | **Shift+click** the bag |

Then click where they go: a page of the backpack, a container, or a bag in your backpack. To reach another page first, click its tab or scroll to it. Before you click, the window shows where each item would land, green where it fits and red where it does not. **Escape** or a right click puts them back.

A whole page goes to the same places on the other page. Items you picked with a box land around the pointer, as one shape.

### What stays behind

An item stays where it was if its place on the other side is taken or lies outside the page. A chest page is smaller than a backpack page, so the backpack's last columns and its last row do not fit one. Nothing is moved to a different place instead. A line in the chat says how many stayed and why.

- A bag cannot go inside another bag.
- CX knows what is in a closed bag only after you have opened it once since you logged in.
- To move items from a bag into a chest, the game needs them in your backpack first. CX does this one item at a time, so the backpack needs room for one item.

### How long it takes

CX asks the server to move one item, waits for the answer, and then asks for the next. On a server that is at most two items a second. In single player it is as fast as the game answers. The button shows how far it is. Press it again, or press **Escape**, to stop. What has moved stays moved.

Turn the button and the box off with `inventory.movepage`. A server can hold this setting, and can refuse the moves themselves.
