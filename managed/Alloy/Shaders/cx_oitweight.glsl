float CxOitWeight(float a, float z, float dz)
{
    return clamp((0.2 + a * a) * 64.0 / pow(1.0 + z * 0.04, 2.0) * exp(-12.0 * dz), 1e-4, 64.0);
}
