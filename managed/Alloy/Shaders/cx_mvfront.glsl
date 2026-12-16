void main()
{
    CxModelShade();
    if (frag.a <= CX_MODEL_FRONT_CUT) discard;
    frag = vec4(1.0 / max(gl_FragCoord.w, 1e-5));
}
