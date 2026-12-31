// The alpha a part's shadow is as thick as, from its record's rot: the part's own, without the fade before the camera, which rot.w has
// in it. A crown or a roof that fades so that the player is seen is still there. While it fades, rot.z holds half that alpha past the
// keyhole's 1 or below its 0 (cx_core::alloy::db::stage::write::dissolve_word).
float CxCastAlpha(vec4 rot)
{
    if (rot.z < 0.0) return rot.z * -2.0;
    if (rot.z > 1.0) return (rot.z - 1.0) * 2.0;
    return rot.w;
}
