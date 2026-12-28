# Sky Engine (Server Policy)

!!! info "Good to know first"
    Read [Server Settings (NWScript)](server-settings-nwscript.md) (stock NWScript `cx_policy`) or [Server Settings (C# / Anvil)](server-settings-anvil.md) (`PolicySet` plugins) first. The field list for profiles is generated: [Sky Engine Field Reference](sky-engine-fields.md).

CX ships its own sky: a physically based atmosphere, volumetric clouds with weather, one or more suns and moons with their phases, the planets of Realmspace, a turning star field, nebulae, lightning, a comet and the Tears of Selûne. It runs on Alloy's Vulkan renderer and replaces the area's sky dome while it draws. It covers the whole view, so the shape of the area's skybox model does not matter: one that is open at the top works too. Your server drives it with `sky.*` policy lines.

The engine does no astronomy. With only a clock it draws a plain day: the sun rises in the east at 6, stands 60 degrees up in the south at noon and sets in the west at 18, a full moon rides nearly opposite the sun with the Tears of Selûne around her, and the stars turn with them. Anything else you say: where the sun and moon are and how fast they turn. The client only rotates them and eases the weather between the states you send, so your server keeps its own calendar and the sky follows it without per-frame traffic. For a sky set by hand, with no clock at all, see [The simple way](#the-simple-way).

## Checking client support

A client that can draw the engine advertises `cx_cap_sky`: `1` for the first version of the engine, `2` for one that also takes the lines marked *(2)* on this page. A version 1 client refuses those lines and draws the rest. The property is live only while Alloy draws on Vulkan and the engine has not failed to build on that machine:

Two things of the second version show under a first version server's lines as well: an aurora, a nebula or a planet in its profile lights the ground at night (`WONDER_LIGHT` 0 turns that off), and the area's own rain and snow hang in curtains under far clouds (`CLOUD_CURTAINS` 0 turns that off).

```c
int CxDrawsSky(object oPC)
{
    return GetPlayerDeviceProperty(oPC, "cx_cap_sky") >= 1
        && GetPlayerDeviceProperty(oPC, "cx_cap_policy") >= 1;
}
```

A vanilla client, or a CX client on the stock renderer, returns `-1` or `0`. Keep your area skies as they are: a client that does not draw the engine draws them.

## Turning it on

```
sky.driver=server
```

With the player's `sky.engine` knob at its default (`auto`), the engine draws while your server holds `sky.driver=server`. `sky.driver=none` or a release hands the sky back to the area. Interiors (areas with no sky) and parts of the dome the area tints with fog keep their stock drawing.

## Keys

Every key except `sky.driver` and `sky.look` takes a JSON object. A field you leave out takes the default given with it. Angles are radians, directions are unit vectors in the area's frame (x east, y north, z up), and a game hour is the hour of `sky.clock`. With no `sky.clock` line the hour is 12 and does not move, so a client sent nothing draws a still noon.

| Key | Fields | Meaning |
| --- | --- | --- |
| `sky.driver` | `server` or `none` | whether the engine draws (with the player's knob at `auto`) |
| `sky.profile.<id>` | any profile field | a named look; `<id>` is 1 to 32 of `a-z`, `0-9` and `_`, at most 16 profiles held |
| `sky.blend` | `a`, `b` (default `a`), `w` 0..1 (default 0), `fade` seconds *(2)* | draw profile `a` blended toward `b` by `w`; an id with no profile draws the defaults. With `fade` the sky eases there from what is on screen, so one line is a whole change of look |
| `sky.over.<id>` *(2)* | `fields`, `weight`, `fade`, `order`, `ease` | a few fields laid over whatever the blend draws: see [Overlays](#overlays) |
| `sky.look` | a look's id | draw one of the looks: see [Looks](#looks) |
| `sky.clock` | `hour`, `rate` (default 0), `seconds` *(2)* | the game hour now, advancing `rate` game hours per real second. `seconds` is a count of real seconds that all your players share, such as the server's uptime: with it every client's clouds, meteors and auroras stand in the same place |
| `sky.sun` | `dir`, `axis` (default `[0, -0.866, -0.5]`), `rate`, `at` | the sun points at `dir` at game hour `at` and turns `rate` radians per game hour about `axis`. With `dir`, `rate` defaults to 0 and `at` to the clock's hour. Without `dir` the sun keeps the built-in arc (`[0, -0.5, 0.866]` at 12, `rate` 0.2618) and the fields you give change it |
| `sky.moon` | as `sky.sun`, plus `phase` 0..1 | the moon. With no line she rides full on the built-in arc, 5 degrees nearer the pole than the point opposite the sun, so a full moon is not in Toril's shadow every night. With no `phase` she is full; a negative phase draws no moon and no Tears. Her face shows her phase wherever she stands, except that a line giving both `dir` and `phase` is lit by the sun where it really is, so your own calendar's eclipses show |
| `sky.stars` | `axis` (default `[0, 0.866, 0.5]`), `angle`, `rate`, `at` | the star field's turn: `angle` at game hour `at`, then `rate` radians per game hour. With `angle`, `rate` defaults to 0 and `at` to the clock's hour. Without it the stars keep the built-in turn (0 at 12, a turn a day), moving with the sun |
| `sky.scene` | `sun`, `moon`, `phase`, `stars`, `cover`, `storm`, `tint` | a still sky set by hand: see [The simple way](#the-simple-way) |
| `sky.weather` | `cover` 0..1, `storm` 0..1, `rain`, `snow` and `dust` 0..1 *(2)*, `tint` (RGB, 1,1,1 is neutral), `fade` seconds (default 0) | eases from what is on screen to these over `fade`; a field left out keeps its target. `rain`, `snow` and `dust` hang the distant curtains of [Weather in the distance](#weather-in-the-distance) |
| `sky.wind` *(2)* | `from`, `speed`, `way`, `was`, `fade` | the wind that carries the clouds: see [Wind](#wind) |
| `sky.meteors` *(2)* | `rate`, `radiant`, `light`, `seed`, `count`, `fade` | a meteor shower: see [Meteor showers](#meteor-showers) |
| `sky.flash` | `power`, `azimuth` (degrees clockwise from north; default: anywhere in view), `kind` (`bolt`, `sheet` or `any`, the default), `thunder` (default true), `hold`, `seed`, `seconds` (default 0.5) | a lightning strike from the storm, now: see [Lightning](#lightning). `hold` true keeps the strike at its brightest, with no new thunder, until a line without it; a line with only `hold` holds without striking |
| `sky.tears` | `on` (default true), `seed` (default 0), `trail`, `spread` and `light` *(2)* | the Tears of Selûne. They show by default wherever the moon does, by night; `{"on":false}` hides them and `seed` picks another layout. The layout holds until a line changes it. `trail` (degrees, -180..180, default 0) parts them from her along her path: 60 sets them 60 degrees behind her, and 0 leaves them round her. `spread` (0.1..12, default 1) is how far apart they lie and `light` (0..4, default 1) how bright they are |
| `sky.comet` | `seed`, `seconds`, `brightness` (default 1), `start` seconds from now (default 0) | one comet crossing over `seconds` |
| `sky.report` *(2)* | a whole number, 0 or more | asks the client what it holds: see [Asking what a client holds](#asking-what-a-client-holds) |

Both default axes are the sky's pole, 60 degrees up in the north. The star field's axis turns the sky behind the stars rather than the stars, so it is written from the other end; with the defaults a positive `rate` moves the sun, the moon and the stars alike, east to west.

An empty value releases a key, `sky.profile.*=` releases every profile and `sky.*=` releases the lot. All of it is session state: a new login starts from nothing, so send the sky on every login.

A line the client cannot read (an unknown key or field, bad JSON, a value out of range) changes nothing and shows in the player's `/policy` report under `refused:` with the reason. Sky lines are applied quietly: they write no line to the client's log when they apply, so a server can send them as often as its clock needs.

## Overlays

An overlay is a handful of profile fields laid over whatever `sky.blend` or `sky.look` draws, under a name of its own. Use one for anything that comes and goes on its own time: an eclipse, an aurora, the planets, something only one player can see. The profile under it stays as it is, so each of them can be moved by a small line. Overlays need `cx_cap_sky` 2.

```
sky.over.aurora={"fields":{"AURORA":1.2,"AURORA_TOWARD":[0,75]},"fade":40}
sky.over.aurora={"weight":0,"fade":40}
```

- `fields`: the profile fields it lays, under the rules of a `sky.profile` line. A field that an earlier line gave and this one leaves out fades away.
- `weight`: 0..1, default 1. How much of it shows over what lies under it.
- `fade`: seconds to ease there from what is on screen, default 0.
- `order`: overlays are laid from the lowest up, default 0. Overlays of the same order lie in the order they first came.
- `ease`: `smooth` (the default) or `linear`. Use `linear` to carry something along by a line now and then, such as a planet given its next place with a `fade` as long as the wait until the line after.

A client holds 16 overlays, with ids under the same rule as a profile's. An empty value takes one away at once, so send a `weight` of 0 with a `fade` first if it should fade out.

## Wind

`sky.wind` carries the clouds. Without it they slide along the look's own `CLOUD_WIND_DIR`.

- `from`: the bearing the wind blows **from**, in degrees clockwise from north, as a weather vane says it.
- `speed`: metres a second, 0..120. Rain slants with it too.
- `fade`: seconds over which the wind turns and changes speed. What already hangs in the sky does not jump, however hard the wind turns.
- `way`: how far the clouds have come so far, in kilometres. Send it to a player who joins late and their clouds stand where everyone else's do.
- `was`: `[from, speed]` of the wind before this one, for the same late player when the change is still under way.

```
sky.wind={"from":292,"speed":14,"fade":60}
```

## Meteor showers

`sky.meteors` lets meteors fall until you change or release it. They show by night, where no cloud hides them.

- `rate`: meteors a minute over the whole sky, 0..240.
- `radiant`: the point they all come from, a direction in the star field's own frame, so it rises and sets with its constellation. While it is under the horizon few are seen. Without one they fall every way.
- `light`: 0..4, default 1. The look's `METEOR_COL` colours them.
- `seed`: picks another set of meteors. `count`: how many have fallen already, for a player who joins late; a shared `sky.clock` `seconds` does the same for a shower whose rate has not changed.
- `fade`: seconds for the shower to build up or die down.

```
sky.meteors={"rate":40,"radiant":[0.33,0.51,0.79],"light":1.4,"fade":120}
```

## Asking what a client holds

Send `sky.report` with any whole number and the client answers in its device properties, which your server reads with `GetPlayerDeviceProperty`. The number comes back last, in `cx_sky_report`, so once you read it there the other three are this question's answer:

| Property | Meaning |
| --- | --- |
| `cx_sky_state` | 1 nothing drives the engine, 2 it is drawing, 3 the player switched it off, 4 it would not build on that machine |
| `cx_sky_refused` | how many of your lines were refused since the last question |
| `cx_sky_held` | a digest of the lines it holds from you |
| `cx_sky_report` | the number you asked with |

The digest is 32-bit FNV-1a with its top bit dropped, over every line held, each as `key=value` and a newline, sorted by key in lower case, the value trimmed as you sent it. It leaves out `sky.flash`, `sky.comet` and `sky.report`. Work out the same number from what you sent: if the two differ, a line went missing or was refused, so send the sky again.

## Sending it from NWScript

`cx_policy` takes the JSON objects as they are, with no need to stringify them:

```c
void CxSendSky(object oPC, float fHour)
{
    if (!CxDrawsSky(oPC))
        return;
    json jSky = JsonObject();
    jSky = JsonObjectSet(jSky, "sky.driver", JsonString("server"));
    jSky = JsonObjectSet(jSky, "sky.clock", JsonParse("{\"hour\": " + FloatToString(fHour, 0, 3) + ", \"rate\": 0.0167}"));
    jSky = JsonObjectSet(jSky, "sky.sun", JsonParse("{\"dir\": [0, -0.5, 0.866], \"rate\": 0.2618, \"at\": 12}"));
    jSky = JsonObjectSet(jSky, "sky.weather", JsonParse("{\"cover\": 0.4, \"fade\": 30}"));
    json jMsg = JsonObjectSet(JsonObject(), "cx_policy", jSky);
    int nToken = NuiCreate(oPC, jMsg, "cx_policy");
    NuiDestroy(oPC, nToken);
}
```

Over `PolicySet` the JSON goes straight after the `=`:

```
sky.driver=server
sky.sun={"dir":[0,-0.5,0.866],"rate":0.2618,"at":12}
sky.weather={"cover":0.85,"storm":0.6,"fade":120}
```

A `rate` of 0.2618 is a full turn in 24 game hours. A sun at `[0, -0.5, 0.866]` at noon is 60 degrees up in the south, and with no `axis` it turns about the sky's pole, so this sun rises in the east at 6 and sets in the west at 18. That is the built-in arc written out: a server that sends only `sky.clock` gets the same sun.

## The simple way

`sky.scene` sets the sky by hand, for a cutscene, a screenshot or a fixed mood. Every field is optional and nothing in it follows the clock:

| Field | Meaning |
| --- | --- |
| `sun` | `[azimuth, elevation]` in degrees: azimuth clockwise from north (90 is east), elevation -90..90 above the horizon. The sun stays there |
| `moon` | the same for the moon |
| `phase` | the moon's phase, 0..1 (0 new, 0.5 full). A negative phase takes the moon and her Tears away while the scene holds |
| `stars` | the star field's turn, in degrees |
| `cover`, `storm` | 0..1, applied at once |
| `tint` | the clouds' RGB tint (1,1,1 is neutral), applied at once |

```
sky.scene={"sun":[250,8],"moon":[80,20],"phase":0.4,"cover":0.3,"tint":[1,0.85,0.7]}
```

A field the scene names wins over the matching key (`sky.sun`, `sky.moon`, `sky.stars`, `sky.weather`) for as long as the scene line is held; the fields it leaves out still come from those keys, or from the built-in sky. Each `sky.scene` line is the whole scene, and `sky.scene=` releases it, so the other keys draw again. The events (`sky.flash`, `sky.comet`) and `sky.tears` keep their own keys. A scene line is checked like any other: an elevation outside -90..90, a number that is not finite, a place that is not two numbers or an unknown field refuses the whole line.

## Profiles

A profile is a look: the colour of the air, the clouds' shapes, the moon's surface, how bright the stars are. The defaults are a complete sky, so a profile only names what it changes:

```
sky.profile.storm={"CLOUDS":1,"SKY_EXPOSURE_DAY":7}
sky.blend={"a":"clear","b":"storm","w":0.25}
```

Each field blends between the two drawn profiles as its row in the [field reference](sky-engine-fields.md) says. The layers (clouds, sun, moon, stars, horizon) blend by their own weights, so a profile that has no clouds fades its clouds out against one that has them. The cloud, sun, moon and star layers are on unless a profile switches one off (`"CLOUDS": 0`, `"MOONDISC": 0`); the painted horizon (`BORDERTEXTURE`) is off unless a profile switches it on. With no profile sent, clouds therefore follow the weather's cover and the moon and her Tears draw. A look's `TEARS` (0..1) says how brightly the Tears show; CX's looks for other planes set it to 0.

### Kinds of cloud

The sky grows five kinds of cloud, and the weather picks the mix. In fair weather it is mostly heaps: cumulus with flat bases and cauliflower tops, from small low puffs to tall ones. As the cover rises they give way to rolls (stratocumulus) and then to flat grey sheets (stratus). A storm raises towers that spread into an anvil at the top, and hangs torn scud under the base. A profile can turn each kind up or off with one column. 1 is the default and leaves it to the weather, 0 never grows that kind, and 2 grows it wherever the cover allows cloud.

- `CLOUD_HEAPS`, `CLOUD_ROLLS`, `CLOUD_SHEETS`, `CLOUD_TOWERS` and `CLOUD_SCUD`: how much of each kind, 0 to 2.
- `CLOUD_ANVIL`: how far a tower spreads at its top, from 0 (a plain column) to 1.
- `CLOUD_BILLOWS`: how strongly heaps bulge into lumps, from 0 (smooth domes) to 2 (ragged).

Torn, racing smoke with no heaps in it, as Avernus has:

```
sky.profile.smoke={"CLOUD_HEAPS":0,"CLOUD_TOWERS":0,"CLOUD_SHEETS":0,"CLOUD_ROLLS":2,"CLOUD_SCUD":2,"CLOUD_BILLOWS":1.7}
```

The cover stays the share of the sky that is cloud, averaged over the hours as the clouds drift past. The clouds come in groups with clear lanes between them, so at any one moment the sky overhead can hold a good deal more or less than the cover says.

### Lit clouds

By default clouds are lit only by the sun, the moon and the sky. For a burning, necrotic or fey sky a profile can give them light of their own. `CLOUD_GLOW` makes the cloud body glow in `CLOUD_GLOW_COL`, more in the thick cores than in the wisps (`CLOUD_GLOW_CORE`). `CLOUD_UNDERLIGHT` lights the clouds from below the deck in `CLOUD_UNDERLIGHT_COL`, as lava or a burning plain would: brightest at the base and dying away up into the cloud (`CLOUD_UNDERLIGHT_FALL`). Both are in screen terms, so the same values read alike by day and by night, and the night's cloud grading leaves them alone. The air under a lit deck, and the area's fog with it, takes on some of the colour (`CLOUD_LIT_AIR`). Both strengths are 0 by default, which leaves the clouds exactly as they were.

A sky over a burning land, with an ember glow in the clouds, a red light from below and red-brown air:

```
sky.profile.fire={"SKY_RAY_SCAT":[0.03,0.011,0.004],"SKY_MIE_SCAT":0.02,"SKY_MIE_EXT":0.024,"SKY_MIE_H":2.5,"SKY_SUN_COLOR":[1,0.55,0.3],"CLOUD_GLOW":0.25,"CLOUD_GLOW_COL":[1,0.5,0.12],"CLOUD_GLOW_CORE":3,"CLOUD_UNDERLIGHT":0.7,"CLOUD_UNDERLIGHT_COL":[1,0.38,0.08]}
sky.blend={"a":"fire"}
```

A cold necrotic glow, for a night over a cursed place:

```
sky.profile.blight={"CLOUD_GLOW":0.2,"CLOUD_GLOW_COL":[0.4,1,0.5],"CLOUD_UNDERLIGHT":0.08,"CLOUD_UNDERLIGHT_COL":[0.3,0.9,0.45]}
```

The glow is added to the light the clouds already get, so in daylight a glow of 0.2 tints white clouds rather than lighting them; it shows best at dusk, at night and under a storm's dark deck. Strengths above about 0.5 make a closed night deck a flat sheet of colour.

### Cloud shadows

The clouds shade the world. When one passes in front of the sun, the ground under it darkens, and so do the grass, the water, the characters and the fog, and the shadow's edge sweeps the area as the wind carries the cloud on. By night Selune's light does the same. Where no sky engine draws, and indoors, nothing changes.

- `CLOUD_SHADOW`: how much of the light the thickest cloud takes, 0 to 1. 0 casts none and costs nothing.
- `CLOUD_SHADOW_SCALE`: how large the shadows lie. At 1, the default, they are true to size, so an area darkens as the sun goes behind a cloud in the sky above it. One cloud often covers a whole area; at 0.2 several patches of sun and shade lie in it at once, which looks well in a wide picture but no longer matches the sun overhead.

Under a closed deck there are no patches, only an even, softer shade.

### Cloud veins

Veins are lines of a light of their own running through the clouds: magma cracks in a hellish deck, lightning crawling through a storm plane's clouds, a necrotic fire in a cursed sky. They lie inside the cloud body, so cloud in front of them hides them, and they follow its shapes: thickest where the cloud is dense and near its base, thinning up into it. They creep slowly through the cloud and beat with a pulse that runs along them like a wave; with `VEINS_FLICKER` they flash and die out instead, as an electric discharge would. Each lights the cloud around it a little (`VEINS_HALO`) and gives some of its colour to the air under the deck and the area's fog (`VEINS_AIR`). They are in display terms like the lit clouds above, so they read the same by day and by night. `VEINS` is 0 by default, which draws none and costs nothing.

The columns, all in the [field reference](sky-engine-fields.md#veins):

- `VEINS`: how bright, 0 to 4.
- `VEINS_COL` and `VEINS_HOT`: the colour at a vein's edges and halo, and at its hottest core.
- `VEINS_SCALE` and `VEINS_WIDTH`: km between veins, and how thick each is as a share of that.
- `VEINS_HALO`: the glow a vein spreads into the cloud around it.
- `VEINS_GATHER`: how much they keep to the thick cores (x) and to the base of the layer (y).
- `VEINS_CREEP`, `VEINS_PULSE` and `VEINS_FLICKER`: how they move: a slow creep, a beat, and 0 (steady magma) to 1 (a nervous discharge).
- `VEINS_AIR`: how much of their light reaches the air and the fog.

The defaults are Avernus's magma: orange lines with yellow cores and a slow beat. The same field turned into electric veins, thin and blue-violet, flickering:

```
sky.profile.storm={"VEINS":1.6,"VEINS_COL":[0.45,0.35,1],"VEINS_HOT":[0.85,0.88,1],"VEINS_WIDTH":0.012,"VEINS_FLICKER":0.85,"VEINS_PULSE":[0.6,0.5],"VEINS_CREEP":20}
```

Veins need clouds to live in: at cover 0 there are none to see. They show best under a low, thick deck, at cover 0.5 and above.

### Lightning

The engine and CX's thunderstorms are one storm. The storm system (the client's thunderstorm settings) decides when a strike falls and plays its thunder; while the engine draws, every strike lights the engine's own clouds from inside, at the place it struck. A sheet glows through the deck and wanders a little while it lasts; a bolt falls from the cloud base, a few kilometres off. Thick cloud between the player and the strike stays a dark shape against the light, and its thin edges glare. Far strikes are dimmer and hazier, and when there is no cloud anywhere the storm looked, the strike is heat lightning low on the horizon, with no bolt and no thunder. The storm's old cloud deck and its darkening of the sky are not drawn while the engine draws, since the engine's own clouds are the storm's.

When it strikes:

- The area's weather drives the sky when your lines leave it alone. Rain or snow sets the cover (0.55 to 0.97 with its density) and the storm (0.3 for rain, 0.15 for snow, more with the area's lightning chance), eased over 6 seconds. A `cover` or `storm` you set, with `sky.weather` or `sky.scene`, wins for that field alone; the other stays the area's.
- The area's lightning chance (the toolset's Chance of Lightning, or the player's `weather.stormchance`) strikes as it always has.
- A `storm` you set strikes on its own, with no lightning chance in the area: none below storm 0.45, the full chance (100) at 0.95, and only over a cover of 0.25 and above. Of the two chances, the larger counts.
- The look scales it: `LIGHTNING_RATE` multiplies the chance, and `LIGHTNING_DRY` adds up to 60 with no storm at all, for a plane that crackles in a clear sky.

The look's lightning, all in the [field reference](sky-engine-fields.md#lightning):

- `LIGHTNING`: how bright a strike lights the clouds, 0 for none.
- `LIGHTNING_COL` and `LIGHTNING_AFTERGLOW_COL`: the colour at the flash and as it dies. Off their defaults they colour the strike, the bolts and the world's flash, unless a lightning colour is set for the area or held by your server (`weather.stormcolor`), which wins.
- `LIGHTNING_RATE`, `LIGHTNING_DRY`: how often, as above.
- `LIGHTNING_BOLTS`: the share of strikes that are bolts to the ground; the rest are sheets in the cloud.
- `LIGHTNING_REACH`: how far through the cloud, in kilometres, a strike's light carries.
- `LIGHTNING_THUNDER`: the share of strikes the player hears; 0 for silent sheets.

CX's looks set them: the stormplane strikes often, violet, with many bolts and lightning in a clear sky; Avernus red-orange; the Feywild rarely, in rose sheets with little thunder; the Plane of Shadow in pale, silent sheets.

`sky.flash` asks the storm for a strike now: it falls in the clouds in view (or at `azimuth`), as a bolt or a sheet as `kind` says, and plays its thunder. If your server plays its own thunder for the strike, send `"thunder":false` so the player does not hear it twice. If the player's thunderstorms are off, the engine draws the strike on its own, a sheet fading over `seconds`, with no bolt and no sound. The same line sent again while its strike still shows is the same strike; sent after, it strikes again.

### Weather in the distance

Rain, snow and blown dust show from afar as grey curtains hanging under the clouds they fall from, slanting with the wind. `sky.weather`'s `rain`, `snow` and `dust` say what is falling; where you leave rain and snow out, the area's own weather does. `CLOUD_CURTAINS` (0..2, default 1) is how plainly they show.

### Fog banks and dust storms

`FOGBANK` stands a bank of fog, smoke or blown dust about the player. It hides the horizon first and the sky overhead last, and the world's own fog closes in with it, so the ground and the sky go together.

- `FOGBANK`: how thick, 0..1. 0 is the default and costs nothing.
- `FOGBANK_SEE`: how far one can see inside it, in metres. `FOGBANK_HEIGHT`: how high it reaches; a low one leaves the sky overhead clear.
- `FOGBANK_COL`: its colour in white light. The sky lights it, so it greys at dusk by itself.
- `FOGBANK_CHURN`: from an even veil (0) to rolling banks (1). `FOGBANK_GRIT`: streaks of driven sand, from none (0) to a howling storm (1).

```
sky.over.fog={"fields":{"FOGBANK":0.9,"FOGBANK_SEE":60},"fade":90}
sky.over.dust={"fields":{"FOGBANK":1,"FOGBANK_SEE":45,"FOGBANK_HEIGHT":400,"FOGBANK_COL":[0.76,0.58,0.36],"FOGBANK_CHURN":0.9,"FOGBANK_GRIT":0.8},"fade":60}
```

### Rainbows, halos and coronas

These are light bent by water and ice in the air. All are 0 by default and cost nothing there.

- `RAINBOW` stands opposite the sun. It shows only while the sun is up and lower than 42 degrees, as a real one does; the outer bow lasts until about 53. `RAINBOW_SECOND` is how bright its outer bow is beside it.
- `HALO` is the ring 22 degrees round the sun, or round a bright Selûne, that high ice cloud draws before the weather turns. `HALO_DOGS` sets a bright patch on each side of it, and `HALO_PILLAR` stands a pillar of light over a low sun.
- `CORONA` draws small coloured rings close about Selûne, and faintly about the sun, as thin cloud does.

### Embers and ash

Motes are small things drifting in the air in front of the sky: embers rising from a burning plain, ash falling, sand blowing past, spores, sparks. They are drawn in three layers at different depths, so the near ones sweep past as the camera turns about the player and the far ones hang in the distance, and they crowd toward the horizon or toward a direction you give. They are part of the sky, so the world in front of them, the ground and everything on it, hides them. A mote either gives light of its own (`MOTES_GLOW` above 0), so it shines at night as an ember does, or is a dull flake that shows only by the light of the sky: dark against a bright sky, and close to gone at night, as ash is. `MOTES` is 0 by default, which draws none and costs nothing.

The columns, all in the [field reference](sky-engine-fields.md#motes):

- `MOTES`: how many, 0 to 1.
- `MOTES_COL` and `MOTES_COL2`: a mote's colour, and the colour a glowing one cools to as it dies.
- `MOTES_SIZE`: a mote's radius in metres.
- `MOTES_DRIFT` and `MOTES_SWIRL`: the wind they ride (x east, y north, z up), and how far each sways off it.
- `MOTES_GLOW` and `MOTES_TWINKLE`: the light of their own, 0 for dull flakes, and whether a glowing mote burns steady or flares and fades.
- `MOTES_DEPTH`: how near the nearest layer is and how far the farthest.
- `MOTES_GATHER` and `MOTES_TOWARD`: how much they crowd, and toward what (the horizon, by default).

The defaults are Avernus's embers: orange, glowing, rising on a slow wind. The same field as grey ash, dull and falling:

```
sky.profile.ash={"MOTES":0.7,"MOTES_GLOW":0,"MOTES_COL":[0.32,0.31,0.3],"MOTES_DRIFT":[0.8,0.3,-0.9],"MOTES_SWIRL":0.7,"MOTES_DEPTH":[6,80],"MOTES_GATHER":0.3}
```

Keep `MOTES_DRIFT` steady while a look draws: where a mote is follows from the drift times the clock, so changing the drift live makes every mote jump.

### Nebula and the Milky Way

A nebula is luminous gas among the stars: a Milky Way across a northern night, the Astral Plane's drifting colour, a strange sky over a fey wood. It has depth. Broad masses of one colour (`NEBULA_COL`) carry threads of a second (`NEBULA_COL2`) along their edges, and here and there a heart of a third (`NEBULA_COL3`) burns inside, where young stars light the gas around them. Dark dust stands in front of it all and hides the stars behind. The gas is fixed among the stars and turns with them through the night. Clouds, the sun and Selune hide it, and it never washes the stars out: where it is thick there are more of them (`NEBULA_STARS`), as in the Milky Way. It is in display terms like the lit clouds, so it reads the same by day and by night, and it comes out as the stars do unless `NEBULA_DAY` keeps it by day. `NEBULA` is 0 by default, which draws none.

The columns, all in the [field reference](sky-engine-fields.md#nebula):

- `NEBULA`: how bright, 0 to 4.
- `NEBULA_COL`, `NEBULA_COL2` and `NEBULA_COL3`: the masses' colour, the threads', and the burning hearts'.
- `NEBULA_HEARTS`: how many hearts burn in it, 0 for none.
- `NEBULA_SCALE`: about how many clouds span the sky, from a few great veils to many small knots.
- `NEBULA_SHAPE`: how stringy the gas is (x), and its contrast, from an even haze to bright knots on dark sky (y).
- `NEBULA_DUST` and `NEBULA_DUST_COL`: the dark dust, and the tint of its lit edges.
- `NEBULA_BAND` and `NEBULA_BAND_AXIS`: gathers the gas into a band this many degrees wide, like the Milky Way, square to the axis; 0 spreads it over the whole sky.
- `NEBULA_DRIFT`: how fast it churns. It loops seamlessly over the day.
- `NEBULA_DAY`: how much of it stays by day.
- `NEBULA_STARS`: how many more stars it brings where it is thick.

The defaults are deep blue gas with rose threads and amber hearts over the whole sky. The same field as a faint Milky Way, a narrow band of grey-white light with dark dust down it, as CX's `icewind` draws it:

```
sky.profile.north={"NEBULA":0.2,"NEBULA_BAND":18,"NEBULA_COL":[0.7,0.76,0.9],"NEBULA_COL2":[0.9,0.85,0.78],"NEBULA_COL3":[1,0.86,0.7],"NEBULA_SHAPE":[0.2,0.5],"NEBULA_DUST":0.65,"NEBULA_STARS":1.5,"NEBULA_SCALE":2.5}
```

A Milky Way should stay faint: at `NEBULA` 0.2 it reads as a band of light, and above about 0.5 it looks like coloured cloud. The Astral Plane's sky (`astral`) is the other end, at 1.3 with `NEBULA_DAY` 1, so the gas fills the sky at every hour.

### Constellations

A profile can place stars of its own and join them into figures.

- `SKY_CONST_STARS`: the stars, three numbers each: x and y, its place on a flat chart of the sky, and the number of the figure it belongs to, counted from 0. `SKY_CONST_COUNT` is how many there are (up to 192). `SKY_CONST_FIGURES` is how many figures they make (up to 32), and `SKY_CONST_CENTRES` the middle of each on the same chart, two numbers a figure. Keep a figure's stars together in the list.
- `SKY_CONST_MAG` and `SKY_CONST_HUE`: how bright each star is beside the others, and whether it burns orange (-1) or blue (1).
- `SKY_CONST_LINES` and `SKY_CONST_LINE_COUNT`: the lines between them (up to 240), two star numbers a line, counted from 0. Both ends belong to one figure. List the figures' lines in the order of the figures.
- `CONST_LINES`: how plainly the lines show, 0..2. 0 is the default, so you can send the figures to everyone and let one player see the lines. `CONST_LINES_COL` and `CONST_LINES_WIDTH` style them.

```
sky.over.chart={"fields":{"CONST_LINES":0.8,"PLANETS_BOOST":1},"fade":1.5,"order":100}
```

`MOON_WASH` (0..1, default 0) lets a high, bright Selûne wash out the faint stars, the nebulae and the Milky Way, as moonlight does.

### Strays

`STRAYS` adds stars that do not keep their place. Each creeps about the spot it belongs to, too slowly for anyone to see it move: a player has to watch the same patch of sky for the better part of an hour to notice that one star no longer stands where it did beside its neighbours. The way goes by the sky's clock, so give your players a shared `sky.clock` `seconds` and they all see the same thing.

- `STRAYS`: how plainly they show, 0..2. `STRAYS_COUNT`: how many there are (up to 16).
- `STRAYS_PLACE`: where each belongs, x and y on the chart `SKY_CONST_STARS` uses.
- `STRAYS_LIGHT` and `STRAYS_COL`: how bright each is, on the scale of `SKY_CONST_MAG`, and its colour.
- `STRAYS_ROAM`: how far each gets from its place in degrees, and how many real minutes a round takes. Up to about 1.5 degrees over 90 minutes nobody sees it move; 5 degrees over 10 minutes is plain to see.
- `STRAYS_DARK`: the dark a stray gathers round itself, its reach in degrees and how much starlight it takes, 0..1. With `STRAYS_LIGHT` 0 that is a hole in the stars.

A red star that writhes about its place, and a dark one that hides the stars behind it:

```
sky.over.odd={"fields":{"STRAYS":1,"STRAYS_COUNT":2,"STRAYS_PLACE":[6,0.9,7.2,0.6],"STRAYS_LIGHT":[1,0],"STRAYS_COL":[1,0.5,0.4,1,1,1],"STRAYS_ROAM":[1.2,90,0.6,240],"STRAYS_DARK":[0,0,1,0.9]}}
```

### The hairstar

`HAIRSTAR` is a comet that hangs in the sky for weeks, where `sky.comet` crosses it in seconds. `HAIRSTAR_PLACE` is where its head stands (compass bearing and height, in degrees), `HAIRSTAR_TAIL` how long its tail is and `HAIRSTAR_HEAD` how wide its glow. It has two tails, as real ones do: a broad curved one of dust in `HAIRSTAR_COL` and a thin straight one of gas in `HAIRSTAR_COL2`. They point away from the sun wherever it stands, unless `HAIRSTAR_ROLL` turns them.

### The great nebulae

Two nebulae of Realmspace have a shape of their own. `GALLEON` is the Galleon Nebula, a ship of many-coloured gas under full sail; `COLORSPRAY` is the Color Spray Nebula, a fan of colour bursting from one bright point. Each is off (0) by default and has:

- `_PLACE`: where it stands, x the compass bearing in degrees and y the height above the horizon. A height under the horizon counts down from 360: 38 degrees below it is 322.
- `_SIZE` and `_ROLL`: how many degrees it spans, and how it leans.
- `_COL`, `_COL2`, `_COL3`: its three colours.

`NEBULAE_TURN` 0, the default, keeps them where they are put; 1 makes each place the one at midnight and turns the nebula with the stars from there. `NEBULAE_DAY` is how much of them stays by day. With `NEBULAE_TURN` 1 the `_ROLL` is read as the nebula stands at midnight; `NEBULAE_UPRIGHT` 1 reads it at the highest point of its path instead, so 0 stands it upright there in every season. In the lore the two stand opposite each other, so Toril never sees both at once, and the Galleon belongs to autumn and early winter. Place them opposite (`[180,38]` and `[0,322]`) and set `NEBULAE_RISE`, how high in degrees a nebula's middle climbs before it shows whole. Nothing of it shows while its middle is under the horizon, so one is always gone before the other comes in. At 0, the default, the edge of one can still be up as the edge of the other rises.

### Planets

Eight worlds of Realmspace can hang in the sky, each a feature of its own that any look may switch on, move, resize and recolour:

| Field | World | Drawn as |
| --- | --- | --- |
| `ANADIA` | Anadia | amber desert cut by canyons, green hills and snow at the poles |
| `COLIAR` | Coliar | a giant of air in grey and white bands, with two great storms |
| `TORIL` | Toril | oceans, lands, ice and weather, for a sky seen from outside the world |
| `KARPRI` | Karpri | a sapphire ocean with great polar caps and a belt of seaweed |
| `CHANDOS` | Chandos | shallow seas whose rock islands slowly rise and sink |
| `GLYTH` | Glyth | burnt green-brown land, four rings of ice and two of its moons |
| `GARDEN` | Garden | drifting earth bound together by one enormous plant |
| `HCATHA` | H'Catha | a flat disc of water with the Spindle at its hub and fog falling from its rim |

Each amount runs from 0 (off, the default, which costs nothing) through 1 to 2, and each world has:

- `_PLACE`: x the compass bearing in degrees, y the height above the horizon.
- `_SIZE`: how many degrees across. The first sun is about 8 degrees across, so 20 is a looming world. Under about 0.3 it is a steady bright point, as the planets look from Toril.
- `_TILT`: how its axis leans, in degrees: x to the right, y toward the viewer.
- `_COL`, `_COL2`, `_COL3`: its colours; the field reference says what each paints.

They share these:

- `PLANETS_TURN`: 1 makes each place the one at midnight and turns the planets with the stars; 0, the default, keeps them where they are put.
- `PLANETS_LIGHT`: the way their light comes from. `0,0,0`, the default, is the sun, wherever it stands, so their phases follow the hour.
- `PLANETS_DARK`: how bright a night side stays. `PLANETS_AIR`: how strongly the air glows round their edges.
- `PLANETS_DAY`: how much of them shows through a day sky.
- `PLANETS_SPIN`: how fast they turn; 1 is a turn in forty minutes.
- `<WORLD>_FAR`: how far that world is, the sun's distance being 1. It sets the phase: a world nearer than the sun wanes to a crescent as it draws close to the sun, and one beyond it stays full. 0, the default, lights it as if the sun were far beyond it.
- `PLANETS_BOOST`: how much easier they are to pick out than they really are, 0..4. 1 swells a world that is only a point and makes it burn steadily brighter, as through a spyglass.

They stand behind Selune and in front of the stars, the nebulae and the suns, so a planet can eclipse a sun's disc. It does not darken the day; `ECLIPSE` does that. Clouds hide them.

A ringed world over a moonlit night, and the Dawn Heralds as two bright points in the morning:

```
sky.profile.glyth={"GLYTH":1,"GLYTH_PLACE":[120,35],"GLYTH_SIZE":24}
sky.profile.heralds={"ANADIA":1,"ANADIA_SIZE":0.2,"ANADIA_PLACE":[95,18],"COLIAR":1,"COLIAR_SIZE":0.25,"COLIAR_PLACE":[102,26]}
```

CX's `wildspace` look shows all eight from the Sea of Night.

### More suns

`SUN2`, `SUN3` and `SUN4` add suns to the first. Each is a real light of the sky: it colours the air and lights the clouds, reddens as it sets, and flares in the lens. The amount is its brightness beside the first sun's, and 0 is off. Each has `_SIZE` (degrees across), `_COL`, and `_APART`, how far it stands from the first in degrees: x behind it along its path through the day, y toward the sky's pole. So the suns rise and set together or one after another, and with a far `_APART` one is always up.

```
sky.profile.twins={"SUN2":0.5,"SUN2_SIZE":4,"SUN2_COL":[1,0.45,0.25],"SUN2_APART":[25,8]}
```

The world's own light, its shadows and the cloud shadows on the ground still follow the first sun alone.

### More Selunes

`MOON2`, `MOON3` and `MOON4` add moons, each another Selune with a size (`_SIZE`, degrees across), a tint (`_COL`) and a place (`_APART`, degrees from the first: x behind her along her path, y toward the pole) of her own. `_PHASE` is how far her phase runs from the first one's, 0 to 1: at 0 they wax together, at 0.5 one is new when the other is full. They keep their places when the first Selune is switched off, and they pass behind her. Only the first has Tears and eclipses, and only she lights the clouds.

```
sky.profile.sisters={"MOON2":1,"MOON2_COL":[1,0.6,0.5],"MOON3":1,"MOON3_PHASE":0.35}
```

### Aurora

Aurora is curtains of light hanging in the upper air: the northern lights, a fey shimmer, a ward over a city. Each curtain is a sheet of fine vertical rays with a sharp, bright lower edge (`AURORA_COL`) that fades upward into a second colour (`AURORA_COL2`). The curtains fold into slow ribbons that drift around the compass, and where a curtain folds you see it edge-on and it burns brighter. They stand in the world, not among the stars: in front of the stars and the nebula, behind the clouds, and the nearer ones stand higher and taller as the far ones sink toward the horizon. A little of their light reaches the air low in the sky and the area's fog, so a bright aurora tints the horizon. They come out as the stars do unless `AURORA_DAY` keeps them by day. `AURORA` is 0 by default, which draws none and costs nothing.

The columns, all in the [field reference](sky-engine-fields.md#aurora):

- `AURORA`: how bright, 0 to 4.
- `AURORA_COL` and `AURORA_COL2`: the colour at the bright lower edge, and the colour toward the tops.
- `AURORA_TOWARD`: where on the compass they hang (x, degrees from north) and how far either side they reach (y); 180 rings the whole sky.
- `AURORA_HEIGHT`: the band of sky they fill, in degrees above the horizon: the lowest edge (x) and the tallest tops (y).
- `AURORA_RAYS`: how fine the rays are.
- `AURORA_FOLD`: how many great folds there are around the compass (x), and how deeply they bend (y).
- `AURORA_SPEED`: how fast the folds drift and the rays ripple. It loops seamlessly over the day.
- `AURORA_DAY`: how much of it stays by day.

The defaults are green curtains fading to violet all around the sky. A far-north aurora hangs low in the north instead; the Feywild's curtains are gold and rose, all around and restless:

```
sky.profile.north={"AURORA":1.3,"AURORA_TOWARD":[0,75],"AURORA_HEIGHT":[8,55],"AURORA_RAYS":1.8}
sky.profile.fey={"AURORA":1,"AURORA_COL":[1,0.78,0.35],"AURORA_COL2":[1,0.38,0.7],"AURORA_HEIGHT":[10,50],"AURORA_FOLD":[8,7],"AURORA_SPEED":3}
```

The aurora, the nebulae and the hairstar also light the ground by night, each in its own colour and by how much of the sky it fills. `WONDER_LIGHT` (0..4, default 1) scales that, and 0 leaves the world to the area's own light.

The rays are fine, so a small window shows a curtain as a smooth glow; they read at 1280x720 and up.

### Shafts of light

Under broken cloud the air fills with shafts of light: bright where the sun comes through a gap, dark behind a cloud, spreading from the sun. They come from the same clouds that shade the ground, so a shaft stands where the ground is lit. They are strongest toward the light and with the sun low; a clear sky and a closed deck show none. By night Selune throws faint ones.

The columns, all in the [field reference](sky-engine-fields.md#shafts):

- `SHAFTS`: how strong, 0 to 4. 1 is natural, and 0 draws none and costs nothing.
- `SHAFTS_COL`: a tint on the light's own colour.
- `SHAFTS_FOCUS`: how closely they gather round the light.

### Eclipse

An eclipse is a dark disc over the sun, with the corona around it: a thin bright ring at the disc's edge and uneven streamers out from it. `ECLIPSE` is how much of the sun the disc covers: at 0.5 a bite is out of it, and toward 1 the corona comes out and the day goes dark. A bead of sunlight can blaze on the disc's edge (`ECLIPSE_BEAD`), the diamond ring of the moment before totality. `ECLIPSE` is 0 by default, which draws none and costs nothing.

The dimming is done where the sun's light enters the sky's maths (the shaders' `SkySunIllum`), not on the finished picture. That one value lights the air, the clouds, the ambient light and the area's fog, so all of them darken and grey together, as they do under a real eclipse, and the sky's exposure, which follows the sun's height and not its light, does not brighten the picture back up. Half the sun covered takes one stop, all but a thirty-second of it five, up to six at totality at `ECLIPSE_DIM` 1. As the sky darkens, the stars, the nebula and the aurora come out as they do at dusk, whatever their `_DAY` columns say.

The eclipse works with the other parts of the sun:

- It is drawn where the sun disc is drawn. With `SUNDISC` 0 there is no disc and no corona, but the sky still dims.
- The lens flare fades with the share of the sun that is covered, so a total eclipse throws no flare. The bead throws none either.
- Below the horizon the disc and the corona are hidden with the sun.

The columns, all in the [field reference](sky-engine-fields.md#eclipse):

- `ECLIPSE`: how much of the sun is covered, 0 to 1.
- `ECLIPSE_COL`: the disc's colour: black for a moon, a deep red for a blood eclipse.
- `ECLIPSE_CORONA_COL` and `ECLIPSE_CORONA`: the corona's colour, how far it reaches in sun radii (x) and how bright it is (y).
- `ECLIPSE_STREAMERS`, `ECLIPSE_RAGGED` and `ECLIPSE_SHIMMER`: about how many streamers, how uneven they are, and how much they stir. The shimmer loops seamlessly over the day.
- `ECLIPSE_BEAD`: the diamond ring's brightness.
- `ECLIPSE_BODY`: what covers the sun. 0, the default, slides a disc over it as `ECLIPSE` rises. 1 is Selûne herself: the dark disc covers what she covers from wherever your `sky.moon` puts her, moment by moment, and `ECLIPSE` is only how strongly the corona and the darkness come out.
- `ECLIPSE_SIZE`: how wide the disc is, the sun being 1. Under 1 a ring of sun always stays.
- `ECLIPSE_DIM`: how much the sky darkens and greys: 1 turns noon nearly to night, 0.5 to a dull dusk, 0 leaves the light as it is.

With only `ECLIPSE` set to 1, the rest at their defaults, it is a total eclipse with a bluish-white corona that turns noon to a deep dusk. A blood eclipse, the disc a deep red, a ragged orange corona, a bead of sun still showing and the day a dull red dusk:

```
sky.profile.blood={"ECLIPSE":0.985,"ECLIPSE_COL":[0.25,0.02,0.01],"ECLIPSE_CORONA_COL":[1,0.55,0.3],"ECLIPSE_RAGGED":0.9,"ECLIPSE_BEAD":2,"ECLIPSE_DIM":0.5}
```

CX's `shadowfell` is a dead sun: a total eclipse that never ends, with a pale thin corona and `ECLIPSE_DIM` 0.7.

## Looks

A look is a whole sky under one name: Avernus's red air and fire-lit clouds, the Astral Plane's star-filled void, a desert's white-hot haze. Each is a profile every client already holds, so one line gives an area its sky:

```
sky.driver=server
sky.look=avernus
sky.scene={"cover":0.6}
```

The looks are data, not code. They come from a 2DA, `cx_skylooks.2da`, with one row per look. CX carries its own copy, and [Sky Engine Looks](sky-engine-looks.md) lists what is in it: each look's id, what it is for, the weather it was made for and the fields it sets. That page is generated from the file CX is built with, so it is the list a player has when your module sends no file of its own.

- `sky.look` takes a plain word, as `sky.driver` does. An id the looks do not hold is refused, and the reason lists the ids they do. `sky.look=` releases it.
- `sky.blend` can name a look as it names a profile you sent: `sky.blend={"a":"shadowfell","b":"avernus","w":0.3}` fades from one to the other. Looks do not count toward the 16 profiles.
- `sky.look=<id>` draws that look alone, as `sky.blend={"a":"<id>"}` would. While it is held it wins over `sky.blend`, the way `sky.scene` wins over the keys it covers. Your `sky.blend` line is kept, and draws again once you release `sky.look`.
- A look sets no weather. Cover, storm and tint stay what `sky.weather` or `sky.scene` says, so send them with the look.
- The first sun is always in the sky, and it lights the sky whatever the look does. A look with no sun disc (`astral`) keeps its noon dark by its exposure, not by taking the sun away; `shadowfell` covers its sun with an [eclipse](#eclipse), which darkens the sky's light itself.

### Pieces, not presets

A look is a set of fields, and every field is one piece of the sky: the colour of the air, how the clouds glow, whether there are stars. None of them belongs to a look. Avernus's fiery clouds are `CLOUD_GLOW`, `CLOUD_UNDERLIGHT` and the cloud veins (`VEINS`) with their colours, and its embers are motes (`MOTES`); give the same fields a blue-violet colour and a flicker, and the clouds belong to a storm plane instead, which is how CX's `stormplane` is made. A look sets the pieces it needs and leaves every other field at its default, so a look without a comet field draws no comet, and one you write for a plane of lightning can borrow Avernus's cloud fire and nothing else.

### The file

`cx_skylooks.2da` is an ordinary 2DA V2.0. Its columns are:

- `Label`: the look's id, 1 to 32 of `a-z`, `0-9` and `_`.
- `Description`: what the look is, in quotes, at most 200 characters. `/sky looks` shows it to players.
- Any of the profile fields in the [field reference](sky-engine-fields.md), by name, in any order. Use only the columns your looks set.

Each cell is `****` (the field's default), a number, or a vector's numbers joined by commas with no spaces (`1,0.35,0.08`). A field that is an array takes its first values the same way. The values follow the rules of a `sky.profile` line: the right count of numbers, finite, and inside the field's range.

A spark plane, with Avernus's old cloud fire turned blue and violet, and a look of black clouds over a green dusk:

```
2DA V2.0

    Label     Description                                                     CLOUD_GLOW  CLOUD_GLOW_COL  CLOUD_UNDERLIGHT  CLOUD_UNDERLIGHT_COL  STARS  SKY_RAY_SCAT
0   sparkplane "Spark plane: violet air, clouds lit blue-white from within."  0.35        0.45,0.55,1     0.6               0.6,0.3,1             0      0.01,0.006,0.03
1   blight     "Blight: black clouds over a sickly green dusk."               0.15        0.4,1,0.5       ****              ****                  ****   0.004,0.02,0.008
```

### Adding or changing a look

Put a `cx_skylooks.2da` in your module, a hak, the override folder or your NWSync content. The game's own resource order decides which file a client sees, as it does for any 2DA, and the file it sees **replaces CX's looks whole**. A look CX carries is not held unless your file has a row for it, so to keep CX's looks and add your own, copy their rows from CX's file (`tools/sky/cx_skylooks.2da` in the CX repository, or the profile lines on [Sky Engine Looks](sky-engine-looks.md)) into yours. With no such file in the game's resources, CX's own looks are the ones held.

- The look `default` is always held: every field at its default. It cannot be restyled, so a row labelled `default` is refused. To change the sky that draws with no look, send a profile and `sky.blend` it, or give your areas a look.
- The client reads the file again when its resources change: entering a module, leaving one, or a new NWSync manifest. A look that is drawing is looked up again in the new set. If its id is gone, the defaults draw instead, and `/sky` says `drawn look <id> (missing: defaults)` until the id is back or the line is released.
- A profile you send under a look's id wins over the look, for `sky.look` and `sky.blend` alike. Give your own profiles other ids unless you mean to replace a look. Release your profile and the look is back.

### Seeing what was refused

A bad part of the file does not stop the rest from loading:

- a column is ignored when it names no field, names a field the engine writes itself each frame (the state fields), or names a field a second time;
- a row is refused when it has the wrong number of cells, a malformed or repeated label, the label `default`, a missing or overlong description, or a cell with the wrong count of numbers, something that is not a number, a value that is not finite or a value out of range; and the rows past 24 looks (`default` included) are refused;
- a file that is not a 2DA V2.0, has no `Label` or `Description` column, or will not read leaves only `default`.

Each refusal names the file, the row and the column. The client writes them to its log when it reads the file, under one line that says where the looks came from:

```
SkyEngine: looks 2 look(s) from the module's cx_skylooks.2da, 1 refused
SkyEngine: looks refused: the module's cx_skylooks.2da row 1 (Bad): the label is not 1..32 of a-z, 0-9 and _; the row is refused
```

`/sky looks` shows the same summary and refusals above the list of looks, and `/sky` says where the looks came from (`looks 10 look(s) from CX's cx_skylooks.2da, 0 refused`) and when one draws: `drawn look avernus (built-in)`, or `(sent profile)` when your profile of that id is the one drawing. Check your file with a test client and `/sky looks` before you ship it.

### Authoring a look in photo mode

[Photo mode](../getting-started/photo-mode.md)'s Sky tab is a way to build a look by eye. Stand outdoors in a test client, enter photo mode with `/photomode`, switch on **CX sky**, pick the look closest to what you want, and move its sliders while the camera looks at the sky. Every profile field has a control, grouped as the [field reference](sky-engine-fields.md) groups them, with the slider running over the field's range; the fields that shape the whole engine sit under **Advanced**. A changed field is marked and can be reset alone.

When it looks right, press **Copy as 2DA row**. The clipboard gets the column header and one row of a `cx_skylooks.2da`, labelled `photo`. The row holds every column whose value is off the schema's default, the look's own and the ones you changed, so it draws the same without the look it started from. Columns are separated by single spaces, which a 2DA reads as it reads aligned ones. A row made over the server's sky, with no profile sent and two fields moved, reads:

```
Label Description CLOUD_GLOW CLOUD_GLOW_COL
0 photo "Made in photo mode over the server's sky." 0.4 1,0.45,0.2
```

A row made over a look carries that look's columns too, so its header is longer. Give the row your own label and description and add it to your file. A client with no clipboard writes the row to `cx.log` and to `cx_photosky.2da` beside its `cx.cfg`.

The tab works through the player's local lines, the same path as `/sky <key>=<value>`: while CX sky is on it holds a local `sky.driver=server` (none is needed where your server holds that line already, and the switch starts on), the look (`sky.look`, or a profile named `photomode` drawn through `sky.blend` once a field is changed), and the scene and event lines its controls set. Leaving photo mode releases those lines and your own lines draw again; switching CX sky off releases them too, and shows the area's own sky until photo mode is left; `/sky clear` releases them as well.

## What the player controls

The `sky.engine` knob (`auto`, `on`, `off`) is the player's alone; a server cannot hold it. `off` keeps the area's own sky whatever the server sends, and `on` draws the engine without `sky.driver=server`.

The `sky.clouds` knob (`low`, `normal`, `high`, `photo`) is the player's too: how finely the clouds are drawn, against what they cost. The clouds stand in the same places at every level. Photo mode draws them at `high` or better.

`/sky` shows the engine's state: whether it draws, the profiles held and drawn, the clock, the weather, the scene fields in force, and the keys the player set locally. A player can try a line locally with `/sky <key>=<value>`, for example `/sky sky.weather={"cover":1}` (the `sky.` prefix is optional). A local line overrides your line for the same key until `/sky clear`; your lines are still checked and kept, and take over again when the local one goes.

The player can also set a scene in words. Each of these adds to the player's own `sky.scene` line and keeps the fields set before:

- `/sky sun <azimuth> <elevation>` and `/sky moon <azimuth> <elevation> [phase]`, in degrees
- `/sky moon <phase>`, and `/sky moon off` for no moon
- `/sky stars <degrees>`
- `/sky weather <cover> [storm]`

`/sky hour <hour> [rate]` sets a local `sky.clock`, and `/sky flash [bolt|sheet] [power]` (power 1 by default; a real strike from the storm, see [Lightning](#lightning)), `/sky comet [seconds]` (30 by default) start the events. `/sky tears off` hides the Tears, and `/sky tears on` or `/sky tears [seed]` (seed 0 by default) shows them. A form given the wrong arguments says what it takes and sets nothing. `/sky clear` drops all of it.

Photo mode's Sky tab sets the same local lines from sliders (see [Authoring a look in photo mode](#authoring-a-look-in-photo-mode)). The server can turn photo mode off with `photo.enabled=0` (the older `free.enabled=0` does the same), which also takes the Sky tab away, but there is no line that keeps photo mode and forbids only its sky; whether a server should be able to is an open question. A local line of any kind changes only what that player sees.

`/sky look <id>` draws a [look](#looks) for the player alone, and `/sky look` or `/sky looks` says where the looks came from, what was refused, and lists them with their descriptions. `sky.look` and `sky.blend` both decide what draws, so a local line for either hides both of yours until `/sky clear`.

If the engine fails to build on a machine, the client logs it once and draws the area's sky until it loads another module or rebuilds its graphics device; a client in that state does not advertise `cx_cap_sky` when it logs in.

## Replacing the engine's shaders

The engine's shaders (`cx_skyengine` and its `cx_se_*` libraries) are embedded in CX and can be overridden from a hak like any Alloy shader. See [Replacing Alloy's Shaders](../shaders/replacing-alloy-shaders.md).
