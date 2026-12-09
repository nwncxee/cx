// The scene fog's terms without the camera: cx_fogdecl with its uEyePos left out, for a stage whose own block carries
// the camera (cx_defblk). The Vulkan translator gathers loose uniforms from the text, past any #ifndef, so the split
// is a file rather than a guard.
uniform vec4 uFogParams;       // (enabled, start, end, 1/(end-start)) -- the engine's fogParams
uniform vec4 uFogColor;        // #132: LINEAR -- the C# side applies the engine's own sRGB curve
                               // to the display-space value before uploading it
uniform vec3 uFogSky;          // #341: (sky mix, height falloff per unit, layer floor world Z)
uniform vec3 uFogSkyColor;     // #341: LINEAR sky colour the fog converges toward
uniform vec4 uFogSun;          // #341: (world direction toward the sun, in-scatter exponent)
uniform vec3 uFogSunColor;     // #341: LINEAR sun colour, already scaled by the in-scatter strength
uniform vec4 uFogHaze;         // x = 1 where outdoor air may haze (a measured sky, no interior, no capture); for cx_plug_haze
uniform vec3 uFogHazeColor;    // LINEAR colour that outdoor air hazes toward, the sky's own
uniform vec4 uFogOrigin;       // fog origin: xyz = the player's feet, w = 1 radial from it, 0 = view depth
// The volumetric fog (FogVolume, vfog.enabled): x = 1 where this pass reads the volume, else the ramp above draws;
// y = depth slices; z = the volume's near distance; w = 1 / log(far / near), the slice mapping cx_vfog inverts.
uniform vec4 uVFog;
uniform mat4 uVFogVp;          // the main view's unjittered view-projection the volume was built on
layout(binding = 32) uniform sampler3D uVFogVol;   // in-scattered light (LINEAR rgb) and transmittance (a) from the eye
