// What cx_part_vmain hands on besides, for a particle whose material gives it a look.
#define CX_EFFECT 1
flat out vec4 vFx;          // CxParticle.fx
flat out vec4 vCell;        // CxParticle.uv
flat out vec2 vNext;        // the lower corner of the flipbook's next cell
uniform vec4 uFxVolume;     // x > 0: a particle is a ball of gas, and what is drawn is a card in front of it that holds its outline
flat out vec4 vBall;        // its centre, and its radius in metres
flat out vec3 vSun;         // the sun that reaches the centre, and the light of the room there
flat out vec3 vRoom;
