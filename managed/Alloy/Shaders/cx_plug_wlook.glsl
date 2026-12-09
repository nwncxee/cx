// cx.shader slot "wlook" (lit stage): void CxPlugWaterLook(CxDraw d, vec3 V, inout vec3 N, inout vec3 albedo,
// inout float film, inout float filmRough, inout float filmF0) -- a layer over a surface after the weather splice:
// its normal, albedo, the standing-water film's coverage and roughness, and the film's head-on reflectance floor.
// uWxIce is the shown freeze (cx.water's ice); CxPlugIcePaintCover/Surface/Albedo (slot "icepaint", included ahead)
// freeze the layer. The default changes nothing.
void CxPlugWaterLook(CxDraw d, vec3 V, inout vec3 N, inout vec3 albedo, inout float film, inout float filmRough,
                     inout float filmF0)
{
}
