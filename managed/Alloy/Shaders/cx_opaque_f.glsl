#version 460 core
// The finished world's alpha set to 1 (Blend::Alpha keeps its colour): from here on every UI draw scales it by how much of
// the world it lets through, which is what frame generation reads there.
out vec4 frag;

void main()
{
    frag = vec4(vec3(0.0), 1.0);
}
