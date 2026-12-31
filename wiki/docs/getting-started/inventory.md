# Inventory Window

CX's inventory window replaces the game's own. Turn it on under **`/settings` → Interface → Inventory** (`inventory.enabled`). It opens with the same key and holds the same items in the same places, and an open container is attached to its side.

## Moving many items at once

You can move a whole page, or part of one, between your backpack, your bags and an open chest. Every item keeps its place in the layout, so a bag you packed by hand looks the same in the chest, and the same again when you take it back.

To move items, first pick them up in one of three ways:

| To pick up | Do this |
| --- | --- |
| Everything on a page | Press **Move page**, in the backpack's bottom bar or a container's title bar |
| Some of a page | Drag a box around the items, starting on an empty cell. With **Alt** held (the left Alt key), you can start on an item too. Then click or drag one of them |
| Everything in a closed bag | **Shift+click** the bag |

Then click where they go: a page of the backpack, the open container, or a bag in your backpack. To reach another page first, click its tab or scroll to it. **Escape** or a right click puts them back.

Over a page, the window shows where each item would land: green where it fits, red where it does not. Over a bag or a tab, only that is coloured: green when at least one item fits.

Between pages of the same size, a whole page lands on the same places. Bags and chests have the same page size, 7 by 5. A backpack page is 10 by 6, so there the shape can slide a few columns or a row, and it follows your pointer. Items you picked with a box always follow the pointer, as one shape.

### What stays behind

An item stays where it was if its place on the other side is taken or lies outside the page. A line in the chat says how many stayed and why.

- A bag cannot go inside another bag.
- The game shows what is in a bag only while it is open, so CX goes by what it last saw there. It asks you to open the bag first if you have not done so since you logged in, or if something changed in it that CX could not see. Dropping a single item on a closed bag does that, and so does adding to a stack in it.
- To move items from a bag into a chest, the game needs them in your backpack first. CX does this one item at a time, so the backpack needs room for one item.

### How long it takes

CX asks the server to move one item, waits for the answer, and then asks for the next. On a server that is at most two items a second, and fewer when the server is slow to answer. A server can ask for a longer wait (`inventory.movepace`), and so can you. In single player it is as fast as the game answers. The button shows how far it is. Press it again, or press **Escape**, to stop. What has moved stays moved.

As when you move an item by hand, each move interrupts what your character is doing. Spells are the exception: the items wait until your character has finished casting.

Turn all of this off with `inventory.movepage`. A server can hold this setting, and can refuse the moves themselves.

## Sorting the backpack

Press **Sort** in the backpack's bottom bar to open its menu:

| Entry | What it does |
| --- | --- |
| Sort this page | Packs the items of this page. If the page is full, an item may wait on another page for a moment |
| Sort all pages | Packs all pages, and fills the first ones first |
| Put locked items back | Brings every locked item back to its place, and moves other items only to make room for it |
| Lock or unlock single items | Click the items you want to lock, one by one. Click one again to unlock it. Press **Done** or **Escape** when you are finished |
| Lock this page's items in their places | Each item keeps the cells it is in now. If you dragged a box around some items first, only those are locked |
| Unlock this page's places, Unlock every place | Gives the locked places up |
| Page I is for | Sets which kinds of item, or which of your own [item groups](#item-groups), the page takes when you sort all pages |
| Sort by | Sets the order, see below |
| Sort from | Sets the corner of a page that is filled first, and whether a page is filled row by row or down the columns |
| Merge stacks when sorting | Puts stacks of the same item together before the sort. Off at first |

### The order

| Sort by | What comes first |
| --- | --- |
| Best fit | Tall items, then wide ones. Items of the same size are grouped by kind and name. This leaves the most room |
| Kind | Armor and clothing, then weapons, potions and scrolls, jewelry and wands, and everything else. Kinds are kept apart |
| Value | The most valuable item or stack. Plot items count as worth nothing, and items you have not identified come last |
| Weight | The heaviest item or stack |
| Name | A to Z |

In every order but Kind, a small item can fill a gap that larger ones before it left. Best fit is the order at first.

Tick **Unusable items last** to put what your character cannot use after everything else, and **Unidentified items together** to do the
same with items you have not identified.

If the backpack is too full to keep the order, the sort packs items by size instead and tells you.

The game does not tell CX about everything. A bag counts by its own weight, without what is in it, and an item with a property that
makes it lighter counts by its normal weight.

### Merging stacks

With **Merge stacks when sorting** on, a sort first puts part stacks of the same item together. A locked stack takes from the others
but is never emptied. This cannot be undone, and if an emptied stack was on your quickbar, that slot stops working.

CX merges only stacks with the same name and the same price for one. The game checks them again, but not every property. If your
server has items that look the same and differ in a hidden way, leave this off.

### Locked places

The quickest way to lock an item is **Alt+click** (the left Alt key). Alt+click it again to unlock it. This also works while a store is open, and on the empty place of an item that is somewhere else.

Some Linux desktops use Alt with the mouse to move windows. If yours does, Alt+click may not reach the game: change that key in the desktop's settings, or pick **Lock or unlock single items** in the menu.

A locked place has a padlock in its corner. **Sort this page** and **Sort all pages** put no other item there. An item you identify stays the same item, if its page was in view in the inventory window after you logged in and before you identified it.

When the item leaves the backpack, for whatever reason, its place waits for it and shows a faint picture of it. Point at the picture to read the item's name. Sort all pages, or put locked items back, and an item of the same type and name goes there.

**CX does not sell a locked item.** While a store is open, a click, a right-click, a drag onto the store and the sell-several prompt all leave it alone and tell you why, wherever the item is in your backpack or on your character. To sell it, Alt+click its place first. You can still drop it, trade it or give it away.

The game does not know about locked places, so something you pick up can still land in one. The next sort moves it out.

#### Items that come back

When you gain the item again, CX moves it back to its place by itself, if the place is free. That works for an item you dropped and picked up, traded away and got back, or bought back from a store. It also works for another item that is the same as far as the game tells your client: the same type, name, picture, price and usable properties. The number in a stack does not count. The game does not tell your client of everything, such as the item's attack bonus, but a better item has a higher price.

- It happens while the inventory window is open. The game does not tell your client where things are in the backpack while the window is closed, so an item you gain then goes back when you next open it.
- An item you move by hand stays where you put it.
- It waits while you sort, move a page, drag something, trade, or sell several things at once.
- Something that joins a stack you already carry becomes part of that stack, and stays there.
- After you log in again, every item counts as new to the game. An item that was away then is known by its looks only.
- If an item comes and goes over and over, CX brings it back three times and then leaves it alone for a few minutes.

Turn this off with `inventory.sortreturn`. A server can hold this setting, and can refuse the moves.

You can move a locked item by hand. Its place stays locked until you unlock it, lock the item somewhere else, or lock another item over it.

### What a page is for

A page takes **anything** at first. You can tick one or more kinds instead: armor and clothing, weapons, potions and scrolls, jewelry and wands, or everything else. Items of a kind go to the pages for that kind first, and to the pages for anything when those are full. A page for one kind takes no other.

Set a page to **Leave it alone** and **Sort all pages** does not touch it. **Sort this page** still sorts it if you ask for that, and a locked item still goes back to it.

Locked places and page settings are saved for each character and server.

### Item groups

You can make groups of your own, such as your healing potions or your crafting materials, and give each one a page. Open **Sort → Page I is for → Edit item groups...** and add a group. Then type what its items are called:

| List | An item is in the group when |
| --- | --- |
| The name contains | The text is anywhere in its name |
| The name is exactly | Its whole name is the text |
| The name starts with, ends with | Its name starts or ends with the text |
| The name matches a regex | The [regular expression](https://docs.rs/regex/latest/regex/#syntax) matches its name |

One match in any list is enough. Press **Enter** after a text to type the next one. The **×** beside a text removes it. The panel shows which items in your backpack match.

CX reads the name as you see it. Colors in a name do not matter, even when only a part of a word is colored, and neither do capitals. In a regex capitals do matter, unless it starts with `(?i)`. An item you have not identified goes by the name it shows until you identify it.

Turn on the group's pages at the bottom of the panel, or tick the group under **Page I is for**. A page can be for several groups and kinds at once. **Sort all pages** then puts each item:

1. on the first page for a group it is in,
2. when those are full, or there is none, on a page for its kind,
3. and then on a page for anything.

Items go to their pages when you sort. Something you pick up lands where the game puts it, until the next sort.

You can have 16 groups with 100 texts each. All your characters share the groups, but each has its own page settings.

### Room and time

A sort needs some free space to move items around. If there is none, it does as much as it can and tells you. Free a few cells and sort again.

While a sort runs, the backpack belongs to it. The window dims, shows how far the sort is, and turns to the page it is working on. Clicks and scrolling do nothing until it is done.

Like the group moves above, a sort asks the server for one thing at a time, on a server at most two a second, and each move interrupts your character. Turning a page counts too. It sends only the moves that are needed, so sorting a tidy backpack again moves nothing. A messy backpack of 60 items can take around a minute on a server.

Press **Stop**, press **Escape** or close the window to end a sort early. What has moved stays moved, so an item may be left waiting on another page. Sort all pages to bring it back in order.

Turn the button off with `inventory.sort`. A server can hold this setting and those of the menu too. What it holds cannot be picked.
