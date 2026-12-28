#version 460 core
#define CX_FS 1
#define CX_LIGHT_LITE 1
in vec4 vColor;
in vec2 vUv;
in float vViewZ;
in vec3 vWorld;
in vec3 vNrm;
in float vSoft;
in vec3 vLight;
flat in int vType;
flat in vec4 vFx;
flat in vec4 vCell;
flat in vec2 vNext;
flat in vec4 vBall;
flat in vec3 vSun;
flat in vec3 vRoom;

uniform sampler2D uTex;
uniform sampler2D uFbColor;   // the scene as it was before the particles, bound for the haze alone
uniform int uFxHaze;          // 1 = this draw bends what is behind it and is nothing itself
uniform int uSoftOn;          // 0 = no depth copy this pass
// cx_core::formats::mtr::effect::Look, lane by lane
uniform vec4 uFxBody;         // glow; cover; what the texel holds: 0 = its alpha is its density, 1 = it is light and its
                              // brightness is; haze in metres
uniform vec4 uFxHeat;         // kelvin at birth and at death, 0 = the texture's own colours
uniform vec4 uFxErode;        // share gone at death, grain, speed, edge
uniform vec4 uFxSoot;         // linear colour of what covers; w = 1 where it is told
uniform vec4 uFxChurn;        // how far it is stirred, in cells; grain; speed
uniform vec4 uFxVolume;       // opacities across the radius, 0 = a card; lumps across it; turns it rolls; how suddenly it swells
uniform sampler3D uFxNoise;   // the air's tiling noise: two fields that have nothing to do with each other
#include "cx_pass.glsl"
#include "cx_scenedepth.glsl"
#include "cx_fogdecl.glsl"
