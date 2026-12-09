// cx.shader slot "contact" (lit stage): float CxPlugContact(vec3 world, vec3 ng, float viewW) -- the share of the sun a
// fragment at <world> (face normal <ng>, view depth <viewW>) keeps past small occluders, 1 = clear. Called only where
// uContactOk says uSceneDepth holds this view's prepass, on a non-cutout fragment the sun reaches and shadows.
// uVP projects as the prepass did. The default blocks nothing.
float CxPlugContact(vec3 world, vec3 ng, float viewW) { return 1.0; }
