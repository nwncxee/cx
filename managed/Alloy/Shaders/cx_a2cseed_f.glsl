#version 460 core
// CX-189: the coverage layer's depth seed -- the scene depth into every sample, so the alpha-to-coverage
// draws test against the opaque world while the colour target stays hardware fast-cleared to zero.
uniform sampler2D uDepth;
void main()
{
    gl_FragDepth = texelFetch(uDepth, ivec2(gl_FragCoord.xy), 0).r;
}
