// What a frame knows of a tuft of procedural blades, asked once at its root by cx_grasstuft_c and read by every vertex
// of its blades: CX_TUFT_RECV words beside the scatter's record of the same number.
//   0 the ground's colour (rgb, display space) and how far it is to be believed
//   1 the sun's visibility at the root, how far the tuft is pressed down, the share of the wind it takes, 1 = in the keyhole
//   2 the lean it is pushed into, in blade heights
// then of a near tuft   3 how much further that was last frame
// and of a far one, which is lit as one (CX_GRASS_FAR)
//   3, 4 the light that comes from everywhere: the sky's and the lamps' (rgb halves), then how wet it is and how open to snow
//   5 the fog's colour (rgb, display space) and how much of it   6, 7 the fog volume's light and what it lets through (halves)
const uint CX_TUFT_RECV = 8u;   // GrassField.TuftWords
