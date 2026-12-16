# ADR-0067 — Share Alloy material handling with model views

Category: Architecture.

## Status

Proposed 2026-12-14. Local design pending validation.

## Context

GuiContent.RouteOf falls back when a pair combines a custom vertex stage with sampling beyond unit zero. A fragment-only twin can recover palette colors but loses vertex deformation. The GUI twin supplies a zero tangent. Compiling a twin alone does not demonstrate correct coverage or normal mapping.

## Decision

Scope the change to 3D model views. Preserve the existing model keys, capability contract, light selection, direction, color and ambient controls. Keep ordinary widgets, fonts and menus on their current paths.

Share world material handling wherever feasible for every supported model type. Preserve paired stages, skinning, painted vertex attributes, time, tangent handedness, UV sets, material maps, runtime parameters, two-sided rendering, coverage and blending. Check anisotropy and emissive response under the existing preview lighting. Avoid asset-specific branches.

The model view supplies the camera, existing lighting and render target. Reuse compatible world shader programs, textures and material caches. Preserve the world time source for deformation and animated materials. Exclude area shadows, fog, rain, wetness and screen-space reflections. Follow the world material's clipping, depth and blending rules, including order-independent transparency when applicable.

Keep each view's mutable state independent. A material-only change updates the existing doll while preserving animation progress, orientation, zoom and framing. A geometry change rebuilds only the affected parts where possible and retains the viewing position unless the caller explicitly changes the camera.

Avoid per-frame allocations and redundant GPU resources. When material rendering fails, use an available fallback and identify the material, shader pair, affected resources and precise failure in diagnostics.

Apply the same renderer to NUI images, cards and held images. Preserve the shared eight-view limit and the 1024-pixel maximum per axis. Share immutable resources and compatible compiled programs. Isolate camera, animation, light and material overrides for each view.

Show the existing stand-in during initial loading. Keep the last complete frame while replacement resources load. On permanent failure, preserve usable material components, falling back to mesh normals or default properties for missing maps. Retain the previous GUI path for unsupported materials and regression comparisons. Report each fallback with enough context to diagnose it.

Preserve alpha across the offscreen target and final composition. Test overlapping translucent surfaces against light, dark and transparent backgrounds. Extend existing Alloy diagnostics for shader pairs, maps, normals, tangents, coverage, depth, blend state, compilation and GPU time. Keep disabled diagnostics out of frame processing.

## Consequences

Test the same material on a model view and in the world under controlled lighting. Include stock regressions, reproducible visual comparisons and before/after renderer benchmarks. Keep private game assets outside the repository.

## Validation and rollout

Use the restart setting `alloy.modelmaterials` for side-by-side development runs. Validate both modes against the same stock assets and synthetic shaders before considering removal of the setting. Keep private fixtures out of the repository.

Compare one world actor and its doll at matching angles. Check skinning, painted motion, normal detail, translucent intersections, back faces and dye updates. Compare camera state across gear changes. Exercise windows, cards and held images. Record graphics hardware, area and camera, then run `/alloy bench` with zero, one and eight model views, during repeated appearance swaps and during continuous dye changes. Check baseline frame time with no views, GPU cost and memory. Collect captures before submission.

### Vulkan model transparency

Use the world renderer's existing OIT mode and material eligibility rules. Alpha-changing custom pairs stay on the hosted path, including the solid interior and blended fringe where applicable. Standard source-over draws eligible for weighted blending use the world's attachment blend states, weighting function and resolve math. A preview records positive front distance in its own image because its camera uses the GUI depth convention. The two background passes reuse the same per-view scratch targets. Shader or target creation failure retains sorted blending.

For a visual comparison, overlap two differently coloured translucent surfaces and rotate the camera with OIT enabled and disabled. Repeat with an alpha-changing shader and inspect the route trace. Check the result on light and dark backgrounds, then resize and close the view. Compare back faces and mirrored UV islands under directional light using a tangent-space normal map. The GUI and world share the surface frame and normal decoding. Their lighting and cameras remain independent.

### Alpha-to-coverage

Model draws carry the same recipe coverage flag as world draws. Only coverage cutouts enter the multisampled pass. The world retains its selected sample count. Model views use 2x for every enabled setting to limit the cost of the offscreen seed and resolve. Disabled coverage or a device limit below two leaves the preview single-sampled. A view allocates one multisampled colour and depth pair on demand. Both background passes reuse it. Closing the view, disabling coverage, resizing or reloading releases the pair.

The world depth-only seed shader copies the current depth into every sample while the multisampled colour target stays fast-cleared to zero. Custom materials keep their model vertex and fragment stages. Hardware coverage consumes their final alpha with blending disabled. A single full-screen resolve composites covered samples over the lit preview (discarding uncovered pixels) and writes the half-covered depth before translucent draws. GUI depth increases away from the camera, so the resolve selects the nearest samples in ascending order. The world uses descending order. For transparent backgrounds the black and white draws recover straight alpha after coverage.

Compare a two-sided card with a graded opacity mask and vertex animation against the same world object at 0, 2, 4 and 8 samples. Check a translucent surface behind it, an opaque object in front, transparent panel edges, resize and simultaneous views. Verify that ordinary cutouts and additive materials keep their existing paths.

### Specular lighting in model views

A model shader can keep the specular and roughness values sampled from its maps. Equality with the incoming material does not imply a diffuse-only material. Model pairs with these maps take the specular shading path even when the custom stage only changes colour or opacity. The preview also supplies its existing directional light and ambient term to the material stage in view space. The material remains responsible for any custom directional response. No world light list is imported.
