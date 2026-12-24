# Photo Mode

Photo mode detaches the camera from your character so you can fly it anywhere within reach, frame a screenshot, or film a shot along a path you laid out. It used to be called the free camera; the old command and settings still work (see [Old names](#old-names)).

## Entering and leaving

Type `/photomode` or `/pm` in chat (they need **Enable chat commands** on, as every CX command but `/settings` does), or open `/settings`, go to **Camera > Photo & Action > Photo mode** and press **Enter photo mode**. You can also bind **Toggle photo mode key** there to enter and leave with one key. Press Escape, or type `/photomode` or `/pm` again, to return to your character.

While the camera is detached:

- the move keys fly it, Space and C move it straight up and down, Z and X roll it, and Shift flies four times as fast;
- the mouse wheel changes the fly speed, and holding the right mouse button looks around;
- the camera stays within **Max distance from character** of your character (25 metres at most, or less if the server's camera limits are stricter);
- entering combat takes you out of photo mode, unless you switch off **Exit on combat**;
- nothing in the world lights up or shows its name under the mouse pointer, wherever the pointer is.

All of these keys can be rebound in the same settings group.

## The toolset

A small panel sits in the bottom-right corner while photo mode is on. Its tabs are along the top: **Sky**, [**Camera**](#the-camera-tab) and [**Color**](#the-color-tab). The panel only takes the mouse while the pointer is over it, so clicks, the wheel and right-drag anywhere else still move the camera.

Press Tab, or the **Hide** button on the panel, to hide it. A hidden panel is not drawn at all, so it is not in your screenshots, and the mouse pointer is hidden with it. Press Tab again to bring it back. The key is **Hide toolset key** (`photo.panelkey`) in the photo mode settings.

## The Sky tab

The Sky tab draws CX's own [sky engine](../server/sky-engine.md) for you alone and lets you change every part of it. It needs the Alloy renderer, and the sky engine must not be switched off in your settings (`sky.engine`). In an interior, where there is no sky, the tab says so instead of showing its controls.

**CX sky** switches it on and off. On draws the CX sky here even if the server does not send one. Off lets everything go back to the sky the server sends, or to the area's own sky.

With the CX sky on, the tab shows:

- **Look**: the arrows step through the looks the game has loaded (CX's own, or the module's `cx_skylooks.2da`), and **Server's sky** keeps whatever look the server sends. Hover a look for its description.
- **Scene**: **By hour** places the sun, Selûne and the stars as the clock would at the hour you choose. **Free placement** puts each one where you want: the bearing and height of the sun and of Selûne, and how far the stars have turned. Moving Selûne's bearing or height switches her on. A control you have not touched shows what is in force now, the server's sky or the engine's own.
- **Selune**: **Selune** switches Selûne, the moon, on and off, **Tears** the Tears of Selûne around her, and **Shuffle** scatters the Tears anew. **Phase** sets her phase, 0 new and 0.5 full. Both are on unless the server or the look says otherwise. When she is on but cannot be seen, a line under the slider says why: the look does not draw her, she is below the horizon, it is day, the clouds hide her, or she is new.
- **Weather**: cloud cover, storm, and a tint for the clouds.
- **Lightning**: **Strike** brings a strike from the storm now, in the clouds in view, as a bolt or a sheet; **Bolt** and **Sheet** choose which. With no cloud in the sky it is heat lightning on the horizon. **Hold** keeps the strike at its brightest, and the storm waits, until you press **Hold** again; holding plays no more thunder. The look's lightning fields (colour, how often, bolts, thunder) are in the **Lightning** section below.
- **Comet** sends a comet across the sky.
- One folding section per part of the sky (atmosphere, clouds, sun, Selûne, stars and so on), with an **Advanced** section at the end for the fields that shape the whole engine. Each section starts with its amount. A colour has a red, a green and a blue slider and a swatch; a direction or a pair of values has one slider for each number. Hover any row for what the field does and its 2DA column name.

A field you have changed is marked, and its **x** button puts it back to the look's value. **Reset all** returns every field and the scene to the look you picked. The line above the buttons says how many fields you have changed.

Your changes last until the game closes. Leaving photo mode stops drawing them and hands the sky back; entering photo mode again brings them back as you left them. To keep a sky for good, save it.

## Saving and loading skies

**Saved**, beside the tabs, shows what you have saved in place of the Sky or Camera tab's controls. Press the tab or **Saved** again to go back.

To save, click the box, type a name and press **Save** or Enter. While you type, no key moves the camera; Escape leaves the box. A saved sky holds the look, every field you changed, the scene (hour or placement, Selûne and her Tears, weather), the picture, and the whole animation with its keys and the camera's path. It does not hold a strike or a comet. You can save a camera path with **CX sky** off, too; loading it leaves the sky alone.

**Load** brings a sky back in place of what you have, stopped at the start of its animation if it has one. **Delete** removes it. A press that would lose something asks for a second one: saving over a sky, loading over changes you have not saved, and deleting. Clicking a sky's name puts the name in the box, to save over it.

Each sky is one file in the `cx-photo` folder of your Neverwinter Nights user folder, beside `cx.cfg` (hover the line over the list to see where). You can give the file to another player or put theirs there. A sky made over the server's sky saves only your own changes, so it looks different on another server. If it uses a look the module does not have, or something your version of CX does not know, the line at the bottom says so and the rest is loaded.

## Animate

**Animate**, the button beside the **CX sky** switch or the switch at the top of the Camera tab, sets the scene in motion. A strip appears along the bottom of the screen with a timeline on it. The timeline has three tracks that play together: **Sky**, **Camera** and **Picture**. Press a track to make the strip's buttons work on it. The Sky track needs **CX sky** switched on; the other two work without it, and indoors.

This section is about the sky, and the strip works the same way for all three. For the camera, see [The Camera tab](#the-camera-tab).

The quickest way in for a sky is one of the starting points on the strip:

- **Day passes** goes once round the clock in a minute, starting from the hour you see, with Selûne and her Tears by night.
- **Storm rolls in** clouds over a clear sky, storms, and clears again.
- **Into look:** goes from the sky you see into the look named beside it, and back.

Each one makes ordinary keys and starts playing. If you already have sky keys, press it twice: it drops them. On a small screen or with a large UI scale the strip shows its controls in two pages, and **More** switches between them.

### Playing

**Play** (or P) starts and pauses, and **Stop** goes back to the start. Paused, the camera and the whole sky stand still, the clouds and the stars too, which is what you want for a photograph. The button after the time says what happens at the end:

- **Loop** goes on from the last key round to the first, so a day that ends where it began has no seam.
- **There and back** turns round and plays backwards.
- **Once** stops there.

**Length** is how long the timeline runs, **Fit** ends it at its last key, and **Speed** is how fast it plays.

Press Tab to hide the toolset and the strip while the timeline goes on playing, so you can record a clean shot. P still plays and pauses. The key is **Play animation key** (`photo.playkey`) in the photo mode settings.

### Keys

A sky key is a whole sky at a moment on the timeline: the look with your changes, the hour or the places you gave the sun, Selûne and the stars, her phase and her Tears, and the weather. **Set key** keeps the sky you see at the playhead. Press a marker to stand on its key, drag it to move the key in time, and drag anywhere else on the timeline to look at any moment. **Duplicate** and **Delete** work on the selected key.

With keys on the timeline the toolset's controls show the moment under the playhead. Move one and the change is stored in the key you stand on. Between keys it makes a new key there, so nothing you change is lost and no other moment changes behind your back. If the sky is playing, it pauses first. Delete the last key, press **Clear**, or switch Animate off, and the toolset goes back to the sky you had before the first key.

For the selected key you can choose how the sky goes on to the next one:

- **Smooth** runs through the keys on one curve, without stopping at each.
- **Linear** keeps one speed.
- **Hold** stands still until the next key, then cuts to it.
- **Curve** is yours to draw. A graph opens over the strip: time runs to the right, and up is how far the change has come. Drag its two handles, flat for slow and steep for fast, or start from one of the four shapes under it. Drawn past the shaded part, the camera goes beyond the next key and settles back; the sky and the picture stop at the key's value.

The hour only ever runs forward: from 22 to 4 is six hours through midnight. **Days** adds whole days on the way, for a sky that wheels round several times. Selûne's phase runs forward too. The sun, Selûne and the stars you placed by hand go the short way round. A feature only one of two keys has, such as an aurora or Selûne, fades in or out. A few values switch halfway instead of easing: how large the clouds' fine detail and their veins are, and how fast an aurora, a nebula or an eclipse's corona stirs.

### Without keys

With no keys on the timeline, Play simply runs the time of day. **Run time** says how fast, from real time to a whole day in ten seconds, forward or back. It needs **By hour** in the Scene section, because a sun placed by hand has no hour to follow. Stop gives you back the hour you had.

**Sky motion** is separate, and works with or without keys: how fast the clouds drift, the aurora moves and the stars twinkle, from still to 120 times. The starting points set it to 10. When a sped-up sky is let go of, because you left photo mode or switched Animate off, the clouds jump back to where they would have been.

The timeline lasts until the game closes, like the rest of the toolset. To keep it for good, [save it](#saving-and-loading-skies).

### Copying a look for a server

**Copy as 2DA row** puts a `cx_skylooks.2da` header and one row on the clipboard. The row holds every column that is off its default, the look's and yours, so it draws the same on its own. Paste the row into a server's file and give it a label and a description to make it a look (see [Sky Engine: Looks](../server/sky-engine.md#looks)). If no clipboard is available, the row is written to `cx.log` and to `cx_photosky.2da` in your CX folder, next to `cx.cfg`, and the panel says where it went.

## The Camera tab

The Camera tab films. It works indoors and outdoors, with or without the CX sky.

### Flying a path

Fly the camera to where the shot starts and press K, or **Add point**. Fly on and press K again, as often as you like, then press P. The camera flies through all the points on one smooth path, turning, rolling and zooming on the way. K is **Add camera point key** (`photo.pointkey`), and it works with the toolset hidden.

Each point is a key on the timeline's Camera track, **Time between points** after the last one. Drag a key to change when the camera gets there. To change where, press the key, fly to a better spot and press **Set key**: flying never changes a key by itself. While the toolset is shown and nothing plays, the path and its points are drawn in the world.

- **Even pace** moves the keys in time so that the camera flies the whole path at one speed.
- **Bring here** moves the whole path to where your character stands now. Use it when you load a path you saved somewhere else.
- **Look at me** keeps your character in the middle of the picture, wherever the keys look. **Follow me** takes the path along as your character walks.
- **Closed loop** makes a looping path fly on from its last point to its first. Without it, the camera cuts back to the start.
- **Orbit**, **Push in** and **Rise** are starting points: once round your character, slowly in to them, or up over them, from where the camera is. They make ordinary keys that you can change.

The path has the camera while it plays. Pause or stop, and it is yours again as soon as you move it. The camera still stays within **Max distance from character**, so a path that leads further out runs along that limit.

### The lens and your hand

**Field of view** is the zoom, **Roll** the tilt, and **Handheld shake** adds the sway of a camera held by hand. With a camera key selected they are that key's, so you can zoom or tilt from one key to the next.

**Smooth flying** (`photo.smooth`) is for flying by hand: the camera takes that long to pick up speed, come to rest and follow the mouse. At 0 it moves at once.

### The picture

- **Focus distance** and **Sharp depth** say how far away the picture is sharp and how deep the sharp part is. **Blur** is how much the rest is blurred; at 0 your own depth of field setting applies. **Focus on me** sets the distance to your character's eyes. Blur needs the Alloy renderer.
- **Color grading** is how much of the [LUT](#the-color-tab) in play is mixed in.
- **Black bars** closes the picture to the 2.39:1 of the cinema, and **Fade to black** does what it says. Both stay when the toolset is hidden.

These have a track of their own. Press **Picture** on the timeline and **Set key**; from then on moving a slider stores it under the playhead, as it does for the sky. Two keys on **Focus distance** pull the focus from one thing to another, and two on **Fade to black** end the shot.

### While recording

- **Hide the pointer with the toolset** and **No highlight under the pointer** are on from the start and keep the mouse out of your shot. Switch the second off if you want to point at things.
- **Walk while the camera's path plays** gives the move keys to your character during playback, so you can act in your own shot.
- **Framing lines** draws the thirds and the middle over the picture, and **Show the camera's path** the path. Both are gone when the toolset is hidden.

## The Color tab

The Color tab makes a color grading LUT without leaving the game: a look for the whole picture that you build with sliders while you watch it, and can then play with. It needs the Alloy renderer, and works indoors and outdoors. The settings have a way straight to it: **Graphics > Post-Processing > Color grading (LUT) > Make your own look**.

The tab starts from the LUT the game is drawing, if there is one, and changes nothing until you do.

- **Starting points** set every slider for you: golden hour, moonlit, teal against orange, faded film, grim, vivid, swamp and sepia. Go on from there.
- **Light** and **Color** are the everyday sliders: brightness, contrast, how far black fades, temperature, tint, saturation, and vibrance, which lifts dull colors more than bright ones.
- **Shadows, midtones, highlights** push the dark, the middle and the bright parts of the picture toward a color each.
- **Curves** say what each brightness becomes. Press the graph to add a point, drag it, and take it out with **Remove point**. **All** curves every color together, and **Red**, **Green** and **Blue** one each.
- **One color at a time** changes the hue, saturation and brightness of just the reds, just the greens and so on. Pick a swatch first.
- **Starting LUT** is another LUT yours is built on, and how much of it to use. Open one under **Saved**.
- **LUT strength** is the setting of that name: how strongly any LUT is mixed in, here and while you play.

Hold **Compare** to see the game without any grading. **Undo** takes back one change at a time, and **Start over** puts everything back to neutral. Your look is kept until the game closes, also when you leave photo mode; save it to keep it for good.

### Saving a look and playing with it

**Use while playing** makes a saved look your LUT outside photo mode too. If the look has no name yet, it asks for one first.

**Saved** lists the LUTs in your game's `override` folder. A name can have up to 16 letters, digits and underscores; capitals and spaces are changed to fit. **Open** brings a look back with all its sliders, **Use** plays with it, and **Delete** removes one you made here. As with skies, a press that would lose something asks for a second one.

Each look is an ordinary `.cube` LUT in a `.txt` file, so you can give it to another player, or to a server's builder (see [Color Grading (3D LUTs)](../assets/color-grading-luts.md)). A LUT from anywhere else opens too, as the LUT yours starts from. Type a name in the box and press **Open** to start from one of the server's own.

If a look's file was changed outside the game, or the LUT it was built on is gone, it opens as it looks but with its sliders at zero, and the line at the bottom says so.

### Areas with a LUT of their own

A module can give areas their own LUTs. Photo mode shows your look over them, but while you play the area's own LUT is used, and the tab says so at the top. Where the server itself sets the colors, the tab says that instead of showing its controls.

## When a server turns it off

A server can turn photo mode off for your session (`photo.enabled=0`), and can hold its fly speed, distance and other feel settings. The toolset draws only for you and changes nothing anyone else sees. A server that keeps depth of field off keeps **Blur** off too.

## Old names

Photo mode was the free camera. The old names keep working, except the command that entered it:

| Old name | Now |
| --- | --- |
| `/free enter` | `/photomode` or `/pm`; the old form no longer enters |
| `/free` with a setting (`/free speed 12`) | `/photo` with the same setting |
| `free.*` settings in `cx.cfg` | read as the `photo.*` setting of the same name, and saved under the new name |
| `free.*` server lines (`free.enabled=0`) | hold the `photo.*` setting of the same name |
