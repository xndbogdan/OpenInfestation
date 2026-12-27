// The air over the traced world, over the frame block (pt_frame.glsl): the
// densities pt_fog_inject.comp fills its grid by and pt_sky_clouds.comp sums
// toward a warpgate's far sky.

// The mist's density at world height `y`, per thousand units.
float density_at(float y) {
    float above = max(y - frame.mist_base, 0.0) / max(frame.mist_height, 1.0);
    return frame.mist_density * (frame.mist_floor + (1.0 - frame.mist_floor) * exp(-above));
}

// The distance fog's density at distance `z` from the eye and world height
// `y`, per thousand units along the ray: none before its start, then such
// that its optical depth reaches fog_depth at the fog's end near the ground,
// as its curve grows it; its top's share above its band.
float fog_density_at(float z, float y) {
    if (frame.distance_fog < 0.5 || z <= frame.fog_near) {
        return 0.0;
    }
    float span = max(frame.fog_end - frame.fog_near, 1.0);
    float x = max((z - frame.fog_near) / span, 1.0e-4);
    float rate = frame.fog_depth * frame.fog_curve * pow(x, frame.fog_curve - 1.0) / span;
    float thin = mix(1.0, frame.fog_above, smoothstep(frame.fog_top, frame.fog_top + frame.fog_band, y));
    return 1000.0 * rate * thin;
}
