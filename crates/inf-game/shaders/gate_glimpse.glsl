// An open warpgate's surface under Vulkan (scene_warpgate.rs): a window into
// the world it leads to with a film of liquid stretched across it. The far
// world stands as if the two places met at the ring, unbent, its own light
// welling up in it; the film's waves swim it and gather that into moving
// lines, and it curls up where it clings to the ring and round its tears,
// which squeezes the view and catches the ring's cold light, never an even
// line.
// Shared by the warp pass (vk_warp.frag), which shows the far world's own
// sky and ground through it, and the tracer's mirrors (pt_trace.comp), which
// show its colours through a still film.

// The clock's seconds wrap at this.
const float GATE_CYCLE = 3600.0;
// The gate's own light: a cold white-blue.
const vec3 GATE_COLD = vec3(0.74, 0.86, 1.0);
const float GATE_TAU = 6.28318530718;

// A value in 0 to 1 for the whole point `p`.
float gate_hash(vec3 p) {
    uvec3 q = uvec3(ivec3(p)) * uvec3(1597334673u, 3812015801u, 2798796415u);
    // Mixed through: a weaker mix left streaks along the cells' diagonals.
    uint n = q.x + q.y + q.z;
    n ^= n >> 16;
    n *= 2246822507u;
    n ^= n >> 13;
    n *= 3266489909u;
    n ^= n >> 16;
    return float(n) * (1.0 / 4294967295.0);
}

// Smooth noise, 0 to 1.
float gate_noise(vec3 p) {
    vec3 cell = floor(p);
    vec3 f = fract(p);
    f = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    return mix(mix(mix(gate_hash(cell), gate_hash(cell + vec3(1.0, 0.0, 0.0)), f.x),
                   mix(gate_hash(cell + vec3(0.0, 1.0, 0.0)), gate_hash(cell + vec3(1.0, 1.0, 0.0)),
                       f.x),
                   f.y),
               mix(mix(gate_hash(cell + vec3(0.0, 0.0, 1.0)), gate_hash(cell + vec3(1.0, 0.0, 1.0)),
                       f.x),
                   mix(gate_hash(cell + vec3(0.0, 1.0, 1.0)), gate_hash(cell + vec3(1.0, 1.0, 1.0)),
                       f.x),
                   f.y),
               f.z);
}

// The far world toward `look` from its colours alone: its sky from its
// `horizon` up to its `zenith`, and its `ground` colour below.
vec3 gate_far(vec3 look, vec3 zenith, vec3 horizon, vec3 ground) {
    float rise = look.y / max(length(look), 1.0e-5);
    return rise > 0.0 ? mix(horizon, zenith, smoothstep(0.0, 0.6, rise))
                      : mix(horizon, ground, smoothstep(0.0, 0.15, -rise));
}

// The light of the far world that wells up in the film, from the colour over
// that world's `horizon`: its hue at its fullest (scene_warpgate.rs's spill),
// and how much there is of it, the more the darker and greyer that colour.
vec4 gate_glow(vec3 horizon) {
    float most = max(horizon.r, max(horizon.g, horizon.b));
    float grey = min(horizon.r, min(horizon.g, horizon.b));
    return vec4((horizon - 0.7 * grey) / max(most - 0.7 * grey, 0.01),
                clamp((1.0 - most + 0.5 * grey) / 0.6, 0.0, 1.0));
}

// `far`, what shows through the film at `disc`, with that light in it
// (`glow`, gate_glow's): the view itself brighter and fuller of colour, and
// light over it, in patches that drift, the view open between them, and along
// the crests of the waves (`curve`, gate_film's); its middle the most, a dark
// place's the more, and none past white.
vec3 gate_welling(vec3 far, vec4 glow, vec2 disc, float curve, float seconds) {
    float heart = max(1.0 - dot(disc, disc), 0.0);
    float drifts = gate_noise(vec3(disc * 1.7 + vec2(0.0, 0.12 * seconds), 0.8 * seconds));
    float crests = max(1.0 / max(1.0 + 0.2 * curve, 0.3) - 1.0, 0.0);
    float grey = dot(far, vec3(0.2126, 0.7152, 0.0722));
    far = max(mix(vec3(grey), far, 1.0 + 0.25 * glow.w), 0.0);
    far *= 1.0 + 1.1 * heart * (0.55 + 0.9 * drifts) * max(1.0 - max(far.r, max(far.g, far.b)), 0.0);
    return far + max(1.0 - far, 0.0) * glow.rgb * heart
        * (glow.w * (0.45 + 0.9 * smoothstep(0.35, 0.75, drifts)) + (0.7 + 1.3 * glow.w) * crests);
}

// The film's rim from `disc`, the opening's radius 1: the way out to it, and
// how far in from it that is (below nothing outside): the ring's circle, all
// of it where that is `closed`, else down its lowest sides, which go straight
// on into the ground from where the circle touches them.
vec3 gate_rim(vec2 disc, bool closed) {
    vec2 at = vec2(abs(disc.x), disc.y);
    if (closed || 0.406 * at.x + 0.914 * at.y > 0.0) {
        float out_to = length(disc);
        return vec3(disc / max(out_to, 1.0e-5), 1.0 - out_to);
    }
    return vec3(disc.x < 0.0 ? -0.914 : 0.914, -0.406, min(1.0 - 0.914 * at.x + 0.406 * at.y, at.y + 1.5));
}

// The holes the film tears in, across its radius.
const float GATE_HOLES = 5.4;

// Where the film holds at `disc` (the opening's radius 1), `open` of the way
// open: the way to the nearest tear and how far off its edge is (below
// nothing in the tear). It lets go as a stretched film of liquid does: holes
// open in it, the first where it clings to the ring, long toward the ring
// that pulls on it, and grow until it hangs by strands; those part, and what
// is left draws in to the middle. It comes the same way backward: a splash
// from the middle, its strands reaching the ring, thickening and closing up.
vec3 gate_hold(vec2 disc, float open) {
    if (open >= 1.0 || open <= 0.0) {
        return vec3(0.0, 0.0, open >= 1.0 ? 9.0 : -9.0);
    }
    // At this much the last of it is gone.
    float gone = 0.6 * (1.0 - open);
    float out_to = length(disc);
    vec2 way = disc / max(out_to, 1.0e-4);
    float stretch = 0.6 * smoothstep(0.05, 0.5, out_to);
    // No hole is round.
    vec2 at = disc * (GATE_HOLES * (1.0 + 0.6 * gone))
        + 0.9 * vec2(gate_noise(vec3(disc * 3.1, 11.0)), gate_noise(vec3(disc * 3.1, 47.0)));
    vec2 cell = floor(at);
    vec3 nearest = vec3(0.0, 0.0, 9.0);
    for (int i = 0; i < 25; i++) {
        vec2 which = cell + vec2(i % 5 - 2, i / 5 - 2);
        vec2 hole = which + 0.1 + 0.8 * vec2(gate_hash(vec3(which, 3.0)), gate_hash(vec3(which, 5.0)));
        float starts = 0.28 * (1.0 - min(length(hole - 0.45) / GATE_HOLES, 1.0)) + 0.36 * gate_hash(vec3(which, 7.0));
        vec2 off = hole - at;
        off -= way * (stretch * dot(off, way));
        float far = max(length(off), 1.0e-4);
        float left = far - min(3.1 * (gone - starts), 0.9);
        if (left < nearest.z) {
            nearest = vec3(off / far, left);
        }
    }
    return vec3(nearest.xy, nearest.z / GATE_HOLES);
}

// How hot the film is, `open` of the way open and `close` closed: as the
// breach strings it, cooling as it closes up.
float gate_hot(float open, float close) {
    return open > 0.0 && close <= 0.0 ? 1.0 - smoothstep(0.2, 0.95, open) : 0.0;
}

// What shows through the film, `far`, while it is `hot`, its nearest tear
// `hold` off: it burns cold and white, its thin edges the longest.
vec3 gate_burning(vec3 far, float hold, float hot) {
    return mix(far, GATE_COLD * 1.15, hot * (0.3 + 0.55 * exp(-max(hold, 0.0) / 0.06)));
}

// How long a touch's ripples last (scene_warpgate.rs's TOUCH_SECONDS) and
// how fast they die away; how tightly they are wound (the more, the slower
// they run) and the shortest there are, in waves to a radius.
const float GATE_TOUCH_SECONDS = 2.6;
const float GATE_RIPPLE_DAMPING = 1.2;
const float GATE_RIPPLE_WOUND = 34.0;
const float GATE_RIPPLE_FINEST = 11.0;

// The ripples `off` from what touched the film `age` seconds ago, a pixel
// `fine`: how steep, outward, and how curved, one at most each. A liquid's
// skin carries its short waves the fastest: they run ahead, the longer come
// after, and each slows and widens as it goes.
vec2 gate_ripples(float off, float age, float fine) {
    float wound = GATE_RIPPLE_WOUND * off * off / (age * age);
    float number = 3.0 * wound;
    float finest = number / (GATE_TAU * GATE_RIPPLE_FINEST);
    float left = exp(-finest * finest * finest * finest) * smoothstep(0.0, 14.0, number)
        * clamp(1.8 - 1.2 * number * fine, 0.0, 1.0) * 0.4 / (0.4 + off);
    return vec2(cos(wound * off), -sin(wound * off)) * left;
}

// The place on the film in the low two bytes of a packed Touch or Passing.
vec2 gate_place(uint word) {
    return vec2(float(word & 255u), float((word >> 8) & 255u)) / 255.0 * 2.0 - 1.0;
}

// The film at `disc` (the opening's radius 1) at `seconds`, stirred `stir`
// hard (1 at rest), a pixel `fine` of the disc: its slope along the disc's
// two axes, and how sharply it curves there (below nothing on a crest, which
// gathers the light through it). Waves of eight lengths run across each
// other over a slow swell, sharp and short at the crest as wind-blown
// water's are, each left out where a pixel is too coarse to hold it: calm at
// the middle at rest and livelier toward the ring and when stirred; the
// ripples of both `touches` (scene_warpgate.rs's packed Touch) spread from
// what touched it, thin and die away; and it swells toward what comes to
// pass through it (`passing`, a packed Passing).
vec3 gate_film(vec2 disc, float seconds, float stir, float fine, uvec2 touches, uint passing) {
    vec2 slope = vec2(0.0);
    float curve = 0.0;
    float lively = 0.5 + 0.45 * dot(disc, disc) + 0.16 * min(stir - 1.0, 4.0);
    vec2 swell = vec2(gate_noise(vec3(disc * 1.7, seconds * 0.21)),
                      gate_noise(vec3(disc.yx * 1.7 + 23.0, seconds * 0.19))) - 0.5;
    vec2 at = disc + 0.3 * swell;
    float number = 2.6;
    float steep = 0.11;
    for (int i = 0; i < 8; i++) {
        float angle = 2.399963 * float(i) + 0.7;
        vec2 way = vec2(cos(angle), sin(angle));
        float phase = dot(way, at) * number + seconds * 0.95 * sqrt(number) + 4.7 * float(i);
        float rise = sin(phase);
        float fall = cos(phase);
        // Each runs in groups: no crest goes on across the whole film.
        float along = dot(vec2(-way.y, way.x), at) * number * 0.31;
        float group = 0.55 + 0.45 * sin(along + 0.6 * sin(1.7 * along + seconds * 0.5) - seconds * 0.4 + 2.3 * float(i))
            * sin(0.19 * phase + 1.9 * float(i));
        float crest = exp(rise - 1.0) * group * clamp(1.8 - 1.2 * number * fine, 0.0, 1.0);
        slope += way * (steep * crest * fall);
        curve += steep * number * crest * (fall * fall - rise);
        // The shorter waves ride toward this one's crests.
        at += way * (0.5 * crest * fall / number);
        number *= 1.5;
        steep *= 0.76;
    }
    slope *= 0.5 + 0.5 * lively;
    curve *= lively;
    for (int i = 0; i < 2; i++) {
        uint touch = touches[i];
        float strength = float(touch >> 28) / 15.0;
        if (strength <= 0.0) {
            continue;
        }
        vec2 from = gate_place(touch);
        float age = max(float((touch >> 16) & 4095u) / 4095.0 * GATE_TOUCH_SECONDS, 0.02);
        vec2 out_from = disc + 0.12 * swell - from;
        float out_by = max(length(out_from), 1.0e-4);
        // They start at its outline, the wider the harder it touched, and no
        // outline is a circle; higher here than there, they are arcs of
        // waves, no whole ring.
        float uneven = gate_noise(vec3(out_from / out_by * 1.3 + 7.0 * from + 60.0, age * 0.4));
        float off = out_by * (0.85 + 0.3 * uneven) - 0.24 * strength * strength;
        if (off <= 0.0) {
            continue;
        }
        float left = strength * exp(-GATE_RIPPLE_DAMPING * age)
            * (1.0 - smoothstep(0.7, 1.0, age / GATE_TOUCH_SECONDS))
            * (0.3 + 1.1 * smoothstep(0.25, 0.7, gate_noise(vec3(disc * 2.2 + 7.0 * from + 20.0, age * 0.8))));
        vec2 ripples = gate_ripples(off, age, fine) * left;
        slope += out_from / out_by * (0.22 * ripples.x);
        curve += 1.6 * ripples.y;
    }
    float close_by = float((passing >> 16) & 255u) / 255.0;
    if (close_by > 0.0) {
        vec2 off = disc - gate_place(passing);
        float swells = 4.0 * close_by * close_by * (3.0 - 2.0 * close_by) * exp(-dot(off, off) / 0.16);
        slope -= off * ((passing & 0x1000000u) != 0u ? swells : -swells);
    }
    return vec3(slope, curve);
}

// How far the film has climbed the ring at `disc` (the opening's radius 1),
// `inside` its rim (gate_rim), at `seconds`, 0 to 1: a narrow lip along
// the rim, wide in places and thin in others, creeping round.
float gate_lip(vec2 disc, float inside, float seconds) {
    float wide = 0.02 + 0.05 * gate_noise(vec3(disc * 2.4 + 17.0, seconds * 0.35))
        + 0.015 * gate_noise(vec3(disc * 9.0 + 3.0, seconds * 0.8));
    return exp(-max(inside, 0.0) / wide);
}

// The surface at `disc` over `far`, what shows through it: `off` its nearest
// edge (the ring's or a tear's), `fine` a pixel there; the film as gate_film
// has it, how far it has gathered at that edge (`lip`), and how squarely the
// look meets it (`facing`, 1 straight on); lit `lit`. Its colour and how
// much of what lies behind it covers.
vec4 gate_surface(vec3 far, vec2 disc, float off, float fine, vec3 film, float lip, float facing,
                  float lit, float seconds) {
    if (off <= 0.0) {
        return vec4(0.0);
    }
    // The light its waves gather, and spread between them.
    float gather = clamp(1.0 / max(1.0 + 0.2 * film.z, 0.3), 0.8, 1.7);
    vec3 color = far * gather;
    // Its skin: turned from the eye, it shows less of what lies through it
    // and more of the ring's light.
    float turned = facing / sqrt(1.0 + dot(film.xy, film.xy) + 5.0 * lip * lip);
    float skin = 0.02 + 0.98 * pow(1.0 - clamp(turned, 0.0, 1.0), 5.0);
    color = mix(color, GATE_COLD * (0.16 + 0.12 * lit), min(skin, 0.6));
    color += GATE_COLD * 0.16 * max(gather - 1.3, 0.0);
    // Over a dark sky the ring's light on its waves is all there is to see
    // of it.
    float dark = max(1.0 - 4.0 * max(far.r, max(far.g, far.b)), 0.0);
    color += GATE_COLD * lit * 0.6 * dark * max(gather - 0.93, 0.0);
    // Where it gathers it catches the ring's lamps, in patches that come
    // and go.
    float gleam = smoothstep(0.42, 0.85, gate_noise(vec3(disc * 5.0 + 40.0, seconds * 1.3)));
    color += GATE_COLD * lit * lip * lip * (0.06 + 0.55 * gleam);
    return vec4(color, smoothstep(0.0, max(1.5 * fine, 0.004), off));
}
