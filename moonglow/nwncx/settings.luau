-- The CX settings an area may hold, one entry per feature. Each mirrors a knob group the client
-- declares (managed/, KnobGroup.Declare) and lets a server hold: key, range and default come from
-- that declaration, so keep them in step with it. `cx.<feature>.<key>` is the variable's name.
-- A feature's quality preset is left out: it follows the player's hardware, not the area's look.
--
-- kind: "check" (an int 0/1), "number" (a float), "choice" (a string from `choices`).
-- master: the feature's switch. The form offers it as "the values below" / `off` (default "No <title>").

return {
    {
        id = "fog",
        title = "Enhanced fog",
        off = "Original flat area fog",
        settings = {
            { key = "enabled", label = "Enhanced fog", kind = "check", default = true, master = true },
            { key = "sky", label = "Sky color blend", kind = "number", min = 0, max = 1, default = 0.75 },
            { key = "extintensity", label = "Exterior intensity (x)", kind = "number", min = 0, max = 3, default = 1 },
            { key = "extdensity", label = "Exterior density (x)", kind = "number", min = 0, max = 3, default = 1 },
            { key = "intintensity", label = "Interior intensity (x)", kind = "number", min = 0, max = 3, default = 1 },
            { key = "intdensity", label = "Interior density (x)", kind = "number", min = 0, max = 3, default = 1 },
            { key = "sun", label = "Sun glow in fog", kind = "number", min = 0, max = 2, default = 0.35 },
            { key = "sunexp", label = "Sun glow focus", kind = "number", min = 1, max = 64, default = 8 },
            { key = "skyband", label = "Horizon blend height", kind = "number", min = 0, max = 1, default = 0.15 },
            { key = "height", label = "Height thinning", kind = "number", min = 0, max = 1, default = 0 },
            { key = "floor", label = "Thinning start height (m)", kind = "number", min = 0, max = 50, default = 0 },
            { key = "origin", label = "Measure from the player", kind = "check", default = true },
            { key = "cull", label = "Cull fully-fogged geometry", kind = "check", default = true },
            { key = "cullz", label = "Cull height (m)", kind = "number", min = 0, max = 500, default = 30 },
        },
    },
    {
        id = "vfog",
        title = "Volumetric fog",
        off = "Classic fog (no volumetric fog)",
        settings = {
            { key = "enabled", label = "Volumetric fog", kind = "check", default = true, master = true },
            { key = "haze", label = "Haze in the air", kind = "number", min = 0, max = 0.9, default = 0 },
            { key = "sun", label = "Sun shafts", kind = "number", min = 0, max = 1, default = 0.5 },
            { key = "lights", label = "Lamp glow", kind = "number", min = 0, max = 4, default = 0.15 },
            { key = "reach", label = "Lamp strength by reach", kind = "number", min = 0, max = 1, default = 0.1 },
            { key = "sky", label = "Fog takes the sky colour", kind = "number", min = 0, max = 1, default = 0.5 },
            { key = "aniso", label = "Forward scattering", kind = "number", min = 0, max = 0.9, default = 0.4 },
            { key = "height", label = "Haze height falloff (/m)", kind = "number", min = 0, max = 0.2, default = 0.08 },
            { key = "floor", label = "Haze floor (m)", kind = "number", min = -20, max = 50, default = 0 },
            { key = "noise", label = "Patchiness", kind = "number", min = 0, max = 1, default = 0.6 },
            { key = "noisesize", label = "Patch size (m)", kind = "number", min = 2, max = 64, default = 16 },
            { key = "wind", label = "Drift speed (m/s)", kind = "number", min = 0, max = 8, default = 1.5 },
            { key = "top", label = "Fog bank height (m)", kind = "number", min = 2, max = 100, default = 15 },
            { key = "aerial", label = "Distance haze", kind = "number", min = 0, max = 1, default = 0.5 },
            { key = "farview", label = "View distance above fog (m)", kind = "number", min = 0, max = 1000, default = 300 },
            { key = "temporal", label = "Frames blended", kind = "number", min = 0, max = 0.98, default = 0.9 },
            { key = "lightshadows", label = "Lamp shadows in fog", kind = "check", default = true },
        },
    },
}
