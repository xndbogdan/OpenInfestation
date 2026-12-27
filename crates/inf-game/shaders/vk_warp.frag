#version 450
// A warpgate over the world drawn, before the HUD, under Vulkan, traced or
// not (scene_warpgate.rs), in three passes.
// The feet pass (Vulkan's raster), before a gate's surface: the light of its
// lightning on the ground, where any strikes it.
// The surface pass, one for each gate, over the pixels it reaches: the
// scenery behind the gate drawn in toward its ring, and swimming in the ring
// before the breach and in the film's tears; its light on what stands round
// it (Vulkan's raster; the tracer lights it itself); and its surface, the
// world it leads to seen as through a window (that world's own sky and
// ground, traced here from its height field) behind a film of liquid
// (gate_glimpse.glsl), the two worlds' grounds run into each other where they
// meet. Where the film is clear to the eye (from behind, or with the craft
// beyond it) it is a thin shimmer of light over this world instead, and the
// scenery is not drawn in. What lies in front of the ring's plane (the
// craft, the ring's own faces) stays as drawn.
// The jolt pass, over the whole frame, as the waking ends and while a
// breach, a crossing or a snap is fresh: the view yanked toward the gate
// with a short shake, the air bent as each shock passes, and the flash round
// the gate.
#include "gate_glimpse.glsl"

layout(set = 0, binding = 0) uniform sampler2D frame_image;
// The world's depth, drawn in the images' top left at `warp.share.xy` of
// their size, as the frame is.
layout(set = 0, binding = 1) uniform sampler2D depth_image;
// The sky of the world the gate leads to, by direction in that world, and
// its ground, blend textures and facts (scene_terrain.rs's ground_tiles,
// scene_warpgate.rs's BlendAtlas and far_facts); each read only where the
// pass's word says it is bound.
layout(set = 0, binding = 2) uniform samplerCube far_sky;
layout(set = 0, binding = 3) uniform sampler2D far_ground;
layout(set = 0, binding = 4) uniform sampler2D far_blends;
layout(set = 0, binding = 5) uniform sampler2D far_facts;
layout(push_constant) uniform Warp {
    // The focal lengths and the centre, in native pixels.
    vec4 view;
    // The native frame's size, the near plane, and the film's clock.
    vec4 frame;
    // The share of the images the world fills; then the surface's ripple
    // and the bend round the ring, or (the jolt pass) the opening's radius,
    // or (the feet pass) its lamps' reach.
    vec4 share;
    // The opening's middle in view space (x right, y up, z ahead), with how
    // far the gate has woken or, below nothing, closed; or the flash. (The
    // feet pass: this and the next three are its lamps, each its place in
    // view space and strength.)
    vec4 centre;
    // The opening's across axis, its radius long, and how open it is; or
    // the three shocks' radii and the view's jolt.
    vec4 across;
    // Its up axis and how clear its film is; or the shocks' strengths.
    vec4 up;
    // The film's swing from the breach, the gate's light, that light's
    // strength on what stands round it and its reach; or the shake.
    vec4 fx;
    // What has touched the surface of late, two, and what is passing through
    // it (gate_glimpse.glsl's gate_film), with how far the ground there is
    // below the middle in its high seven bits, in hundredths; and the pass,
    // 1 the jolt, 16 the feet, else the surface, with 2 where the far
    // world's sky is bound, 4 where its ground and facts are and 8 where the
    // ring goes all round; in the second byte the glow where the bolts meet,
    // in the third the flash's share of its light, and in the last how far
    // ground stands in the opening.
    uvec4 colours;
} warp;
layout(location = 0) in vec2 v_texture;
layout(location = 0) out vec4 o_color;

// The images' pixels the world is drawn over.
vec2 drawn_size() {
    return warp.share.xy * vec2(textureSize(frame_image, 0));
}

// The view-space direction through native pixel `native`, its z 1.
vec3 ray_at(vec2 native) {
    return vec3((native.x - warp.view.z) / warp.view.x, -(native.y - warp.view.w) / warp.view.y,
                1.0);
}

// The native pixel view-space `point` (ahead of the eye) lands on.
vec2 native_of(vec3 point) {
    return vec2(warp.view.z + warp.view.x * point.x / point.z,
                warp.view.w - warp.view.y * point.y / point.z);
}

// The frame at native pixel `native`, inside what was drawn.
vec3 frame_at(vec2 native) {
    vec2 size = drawn_size();
    vec2 pixel = clamp((native + 0.5) / warp.frame.xy * size, vec2(0.5), size - 0.5);
    return texture(frame_image, pixel / vec2(textureSize(frame_image, 0))).rgb;
}

// The view depth of what was drawn at native pixel `native`; the sky's is
// endless.
float drawn_at(vec2 native) {
    vec2 size = drawn_size();
    ivec2 texel = clamp(ivec2((native + 0.5) / warp.frame.xy * size), ivec2(0), ivec2(size) - 1);
    float depth = texelFetch(depth_image, texel, 0).r;
    return depth >= 1.0 ? 1.0e9 : warp.frame.z / max((1.0 - depth) * 1.001, 1.0e-7);
}

// The far world is as wide as its 16-bit places reach; its ground comes in
// the tiles its terrain is drawn in, coarse or fine.
const float FAR_WIDE = 65536.0;

float tile_wide() {
    return FAR_WIDE / float(textureSize(far_ground, 0).x);
}

vec4 fact(int which) {
    return texelFetch(far_facts, ivec2(which, 0), 0);
}

// The look from `from` along `way` over the far ground, `limit` units at
// most: where it meets it (below nothing: nowhere), then where it passes
// closest over a crest and by how many of its pixels, one at most (each
// `pixel` radians wide, `before` units already behind the look). It goes tile
// by tile, each a sheet between its four corners that the look meets at a
// square's root: no ridge and no hollow is stepped over.
vec3 ground_walk(vec3 from, vec3 way, float limit, float before, float pixel) {
    float rise = fact(3).w;
    float top = fact(5).w;
    float wide = tile_wide();
    vec2 at = from.xz / wide;
    vec2 run = way.xz / wide;
    vec2 cell = floor(at);
    // The look's length to the tile's far sides, and across a whole tile.
    vec2 each = 1.0 / max(abs(run), vec2(1.0e-9));
    vec2 next = mix(cell + 1.0 - at, at - cell, lessThan(run, vec2(0.0))) * each;
    float along = 0.0;
    vec2 passing = vec2(-1.0, 1.0);
    vec2 crest = passing;
    while (along < limit && (way.y < 0.0 || from.y + way.y * along <= top)) {
        float to = min(min(next.x, next.y), limit);
        float span = to - along;
        vec4 corner = (textureGather(far_ground, (cell + 1.0) / vec2(textureSize(far_ground, 0)), 0).wzxy * 255.0
            - 128.0) * rise;
        vec2 slope = corner.yz - corner.x;
        float twist = corner.x - corner.y - corner.z + corner.w;
        vec2 part = at + run * along - cell;
        // Over the ground `s` units on: over + (grows + bends * s) * s.
        float over = from.y + way.y * along - corner.x - dot(slope, part) - twist * part.x * part.y;
        float grows = way.y - dot(slope, run) - twist * dot(part, run.yx);
        float bends = -twist * run.x * run.y;
        float root = grows * grows - 4.0 * bends * over;
        float down = root >= 0.0 ? sqrt(root) - grows : 0.0;
        if (over <= 0.0 || (down > 0.0 && 2.0 * over <= down * span)) {
            return vec3(along + (over > 0.0 ? 2.0 * over / down : 0.0), crest);
        }
        // The least of it here, square to the ground.
        float least = bends > 0.0 ? clamp(-0.5 * grows / bends, 0.0, span) : span;
        vec2 tilt = (slope + twist * (part + run * least).yx) / wide;
        float passes = (over + (grows + bends * least) * least)
            / (length(vec3(tilt, 1.0)) * pixel * (before + along + least));
        if (passes < passing.y) {
            passing = vec2(along + least, passes);
        }
        along = to;
        // Clear of the ground by a pixel again, it has passed a crest.
        if (over + (grows + bends * span) * span > pixel * (before + along)) {
            crest = passing.y < crest.y ? passing : crest;
            passing.y = 1.0;
        }
        if (next.x < next.y) {
            cell.x += run.x < 0.0 ? -1.0 : 1.0;
            next.x += each.x;
        } else {
            cell.y += run.y < 0.0 ? -1.0 : 1.0;
            next.y += each.y;
        }
    }
    return vec3(-1.0, passing.y < crest.y ? passing : crest);
}

// The blend texture `rank` at `uv`, its texels filtered over `wide` of it.
vec3 blend_at(int rank, vec2 uv, float wide) {
    float side = fact(4).w;
    float level = clamp(log2(max(wide * side, 1.0)), 0.0, log2(side));
    vec3 sum = vec3(0.0);
    for (int step = 0; step < 2; step++) {
        float at = min(floor(level) + float(step), log2(side));
        float across = side * exp2(-at);
        // Each level lies under the last, so many rows of textures high.
        vec2 from = vec2(rank % 8, rank / 8) * across + vec2(0.0, 2.0 * fact(6).y * (side - across));
        vec2 texel = from + clamp(uv * across, 0.5, across - 0.5);
        float share = step == 0 ? 1.0 - fract(level) : fract(level);
        sum += share * textureLod(far_blends, texel / vec2(textureSize(far_blends, 0)), 0.0).rgb;
    }
    return sum;
}

// The far ground at `at`, between its corners: how high it is, and how light.
vec2 ground_at(vec2 at) {
    vec2 ground = textureLod(far_ground, at / FAR_WIDE + 0.5 / vec2(textureSize(far_ground, 0)), 0.0).rg;
    return vec2((ground.r * 255.0 - 128.0) * fact(3).w, ground.g);
}

// How squarely the look `way` meets the far ground at `at`.
float ground_facing(vec2 at, vec3 way) {
    vec4 corner = (textureGather(far_ground, (floor(at / tile_wide()) + 1.0) / vec2(textureSize(far_ground, 0)), 0).wzxy
        * 255.0 - 128.0) * fact(3).w;
    vec2 slope = 0.5 * (corner.yz - corner.x + corner.w - corner.zy) / tile_wide();
    return abs(dot(way, normalize(vec3(-slope.x, 1.0, -slope.y))));
}

// The far ground's colour at `at`, `wide` units of it to a pixel: its tile's
// texture in the light its corners hold (the raster's baked, or the
// tracer's) and the sun's colour.
vec3 ground_colour(vec2 at, float wide) {
    vec2 tile = at / tile_wide();
    vec2 part = fract(tile);
    uvec2 word = uvec2(texelFetch(far_ground, ivec2(floor(tile)) & (textureSize(far_ground, 0) - 1), 0).ba * 255.0 + 0.5);
    vec2 first = vec2(word.y & 1u, (word.y >> 1) & 1u);
    vec2 across = vec2((word.y >> 2) & 1u, (word.y >> 3) & 1u) - first;
    vec2 along = vec2((word.y >> 6) & 1u, (word.y >> 7) & 1u) - first;
    return blend_at(int(word.x), first + across * part.x + along * part.y, wide / tile_wide())
        * ground_at(at).y * fact(1).rgb;
}

// A painted sky toward `look`: its clouds as the game hangs them, a band of
// two rows of five tiles going round four times; and twice more up to the
// zenith, where the game's sky is empty, in half as many tiles each time.
vec3 painted_at(vec3 look) {
    float high = asin(clamp(look.y, -1.0, 1.0));
    float row = high < 0.613 ? (tan(high) - 0.021) / 0.341 : 2.0 + (high - 0.613) / 0.2395;
    row = clamp(row, 0.0, 5.999);
    float round = (atan(look.x, look.z) / 0.314159 - 0.5) * exp2(-floor(0.5 * row));
    // The band's upper row comes first.
    int rank = 56 + (int(row) % 2 == 0 ? 5 : 0) + int(mod(floor(round), 5.0));
    return blend_at(rank, vec2(fract(round), 1.0 - fract(row)), 0.0);
}

// The far world's sky toward `look`: its own where the device made it, its
// painted one where it keeps that, else from its colours.
vec3 sky_at(vec3 look) {
    if ((warp.colours.w & 2u) != 0u) {
        return min(textureLod(far_sky, look, 0.0).rgb, vec3(1.5));
    }
    if (fact(6).y > 7.5) {
        return painted_at(look);
    }
    return gate_far(look, fact(3).rgb, fact(4).rgb, fact(5).rgb);
}

// The far water at `at` seen along `way`: its texture in retail's flat shade
// of 6 of 15, and the sky in its waves the more the flatter it is seen.
vec3 water_colour(vec2 at, vec3 way, float wide, float seconds) {
    vec3 liquid = blend_at(55, fract(at / tile_wide()), wide / tile_wide()) * fact(1).rgb * 0.4;
    float mirrors = fact(6).x;
    if (mirrors <= 0.0) {
        return liquid;
    }
    vec2 waves = vec2(gate_noise(vec3(at * 0.021, seconds * 0.7)), gate_noise(vec3(at.yx * 0.023 + 40.0, seconds * 0.8)))
        - 0.5;
    vec3 normal = normalize(vec3(waves.x * 0.16, 1.0, waves.y * 0.16));
    float share = mirrors + (1.0 - mirrors) * pow(1.0 - clamp(-dot(way, normal), 0.0, 1.0), 5.0);
    vec3 off = reflect(way, normal);
    return mix(liquid, sky_at(vec3(off.x, abs(off.y), off.z)), share);
}

// The place in the far world `at` from the opening's middle there: right of
// it, and on along the way a craft comes out.
vec2 far_place(vec2 at) {
    float heading = fact(0).w;
    float c = cos(heading);
    float s = sin(heading);
    return fact(0).xz + vec2(at.x * c + at.y * s, at.y * c - at.x * s);
}

// The look `way` (right, up and on through the opening) in the far world.
vec3 far_way(vec3 way) {
    vec2 on = far_place(way.xz) - fact(0).xz;
    return vec3(on.x, way.y, on.y);
}

// How thick the far world's mist lies along `way` from `from` over the next
// `span` units (pt_air.glsl's density_at, summed).
float mist_along(vec3 from, vec3 way, float span) {
    vec4 mist = fact(7);
    vec2 above = max(vec2(from.y, from.y + way.y * span) - mist.z, 0.0) / mist.y;
    float thins = above.y - above.x;
    float mean = abs(thins) > 0.01 ? (exp(-above.x) - exp(-above.y)) / thins : exp(-above.x);
    return 0.001 * mist.x * span * mix(mean, 1.0, mist.w);
}

// The far `land`, `shade` its light, as its world shows it `gone` units off
// along a look that has come `span` of them there: in the air's `haze` that
// way as the tracer has it, or as retail does, whose textured ground fades
// out into plain hills of the fog's colour, the more shaded the farther
// (terrain_draw's far_shade), that melt into the haze past the view's end.
vec3 aired(vec3 land, vec3 shade, vec3 haze, vec3 from, vec3 way, float span, float gone) {
    vec4 fog = fact(2);
    if (fog.w > 0.0) {
        float deep = max((gone - fog.x) / (fog.y - fog.x), 0.0);
        return mix(haze, land, exp(-fog.z * pow(deep, fog.w) - mist_along(from, way, span)));
    }
    float starts = fog.y + 256.0;
    vec3 hills = fact(5).rgb * mix(vec3(1.0), shade, clamp((gone - starts) / (starts + 2048.0), 0.0, 1.0));
    float view = fact(6).z;
    return mix(mix(land, hills, clamp((gone - fog.x) / (fog.y - fog.x), 0.0, 1.0)), haze,
               smoothstep(view, 1.6 * view, gone));
}

// The far world from `from` along `way` (its axes, `way` unit long): `before`
// units already behind the look, a pixel `pixel` radians wide. A crest it
// passes closer over than a pixel covers its share of that pixel.
vec3 far_through(vec3 from, vec3 way, float before, float pixel, float seconds) {
    float view = fact(6).z;
    float plane = fact(1).w;
    float to_water = way.y < -1.0e-5 && from.y > plane ? (plane - from.y) / way.y : 1.0e9;
    vec3 met = ground_walk(from, way, min(view, to_water), before, pixel);
    // Its haze is the sky low over the horizon that way.
    vec3 haze = sky_at(normalize(vec3(way.x, max(way.y, 0.02), way.z)));
    vec3 color = way.y < 0.0 ? haze : sky_at(way);
    // What the look ends on, then the crest it all but touched.
    vec2 ends = vec2(met.x >= 0.0 ? met.x : to_water < view ? to_water : -1.0, met.y);
    for (int part = 0; part < 2; part++) {
        if (ends[part] < 0.0) {
            continue;
        }
        vec2 at = from.xz + way.xz * ends[part];
        float gone = before + ends[part];
        bool wet = part == 0 && met.x < 0.0;
        // Seen flat, a pixel is long: between its width and its length.
        float wide = pixel * gone / sqrt(min((wet ? -way.y : ground_facing(at, way)) + 0.12, 1.0));
        vec3 land = wet ? water_colour(at, way, wide, seconds) : ground_colour(at, wide);
        vec3 shade = wet ? vec3(1.0) : ground_at(at).y * fact(1).rgb;
        color = mix(color, aired(land, shade, haze, from, way, ends[part], gone), part == 0 ? 1.0 : 1.0 - met.z);
    }
    return color;
}

// The frame at native pixel `native`, between its pixels by a Catmull-Rom
// curve over four by four of them and held within the nearest four's
// range: moved a part of a pixel, the picture stays as sharp as it was
// (two-pixel blending softens it).
vec3 frame_sharp(vec2 native) {
    vec2 size = drawn_size();
    vec2 pixel = clamp((native + 0.5) / warp.frame.xy * size, vec2(0.5), size - 0.5) - 0.5;
    ivec2 base = ivec2(floor(pixel));
    vec2 part = pixel - vec2(base);
    ivec2 last = ivec2(size) - 1;
    vec4 wx = vec4(((-0.5 * part.x + 1.0) * part.x - 0.5) * part.x,
                   (1.5 * part.x - 2.5) * part.x * part.x + 1.0,
                   ((-1.5 * part.x + 2.0) * part.x + 0.5) * part.x,
                   (0.5 * part.x - 0.5) * part.x * part.x);
    vec4 wy = vec4(((-0.5 * part.y + 1.0) * part.y - 0.5) * part.y,
                   (1.5 * part.y - 2.5) * part.y * part.y + 1.0,
                   ((-1.5 * part.y + 2.0) * part.y + 0.5) * part.y,
                   (0.5 * part.y - 0.5) * part.y * part.y);
    vec3 sum = vec3(0.0);
    vec3 least = vec3(1.0e9);
    vec3 most = vec3(-1.0e9);
    for (int y = 0; y < 4; y++) {
        for (int x = 0; x < 4; x++) {
            vec3 texel = texelFetch(frame_image, clamp(base + ivec2(x - 1, y - 1), ivec2(0), last), 0).rgb;
            sum += texel * wx[x] * wy[y];
            if (x > 0 && x < 3 && y > 0 && y < 3) {
                least = min(least, texel);
                most = max(most, texel);
            }
        }
    }
    return clamp(sum, least, most);
}

// How far out from the gate's middle the air bends what lies behind it, in
// radii.
const float LENS_TO = 3.2;

// Whether nothing is drawn in front of the place `disc` on the gate's plane,
// clear by a pixel and a half: an edge's own colour runs into the pixels
// beside it.
bool lens_clear(vec3 middle, vec3 across, vec3 up, vec2 disc, float margin) {
    vec3 from = middle + across * disc.x + up * disc.y;
    if (from.z <= 0.0) {
        return false;
    }
    vec2 native = native_of(from);
    vec2 off = 1.5 * warp.frame.xy / drawn_size();
    float nearest = drawn_at(native);
    for (int i = 0; i < 4; i++) {
        nearest = min(nearest, drawn_at(native + off * vec2(i % 2 * 2 - 1, i / 2 * 2 - 1)));
    }
    return nearest > from.z + margin;
}

// Where what is drawn at native pixel `native` stands by the gate, in radii:
// across the opening, up it and past its plane along `away`.
vec3 solid_at(vec2 native, vec3 middle, vec3 across, vec3 up, vec3 away) {
    vec3 at = ray_at(native) * drawn_at(native) - middle;
    float radius = length(across);
    return vec3(dot(at, across) / radius, dot(at, up) / radius, dot(at, away)) / radius;
}

// How the surface drawn at view-space `at` faces, toward the eye.
vec3 facing_at(vec3 at) {
    vec3 face = cross(dFdx(at), dFdy(at));
    float size = length(face);
    face = size > 0.0 ? face / size : vec3(0.0, 0.0, -1.0);
    return dot(face, at) > 0.0 ? -face : face;
}

// The share of the light at view-space `lamp`, which reaches `reach` units,
// that falls on a surface at `at` facing `face`: by distance and by how it
// faces it.
float falls_on(vec3 at, vec3 face, vec3 lamp, float reach) {
    vec3 to_lamp = lamp - at;
    float far = length(to_lamp);
    float fall = max(1.0 - far / reach, 0.0);
    return fall * fall * (0.15 + 0.85 * max(dot(face, to_lamp / max(far, 1.0)), 0.0));
}

// The light that wells up in the gate (gate_glimpse.glsl's gate_glow); cold
// where it leads to another world than the one bound here, whose horizon only
// the tracer has.
vec4 welling() {
    return gate_glow((warp.colours.w & 4u) != 0u ? fact(4).rgb : GATE_COLD);
}

// The colour the gate lights what stands round it in (scene_warpgate.rs's
// spill).
vec3 spill() {
    return (warp.colours.w & 4u) != 0u ? 0.2 * GATE_COLD + 0.8 * welling().rgb : GATE_COLD;
}

// Where the two worlds' grounds meet they run into each other: how much of
// the far one lies at `at`, a place by the gate in radii (across the opening,
// and past its plane as the eye looks), a pixel `wide` of it: none well this
// side of the opening, all of it well past. This world's runs in through the
// middle, the far one's comes out along the ring's feet, in patches that
// break up by its own `grain` (how much brighter than the rest it is there),
// and a dusting round them. Where the far ground lies lower, a `ledge` of up
// to 1, this one's runs on in through the opening and breaks off there.
float far_share(vec2 at, float grain, float wide, float ledge) {
    float out_by = abs(at.x);
    float past = at.y > 0.0 ? at.y / 1.3 : -length(vec2(max(out_by - 0.45, 0.0), at.y)) / 0.65;
    float feet = smoothstep(0.2, 0.6, out_by) * (1.0 - smoothstep(0.7, 1.0, out_by)) * (1.0 - smoothstep(0.0, 0.55, -at.y));
    past += mix(0.9 * feet, -0.6, ledge);
    float sum = 0.0;
    float weight = 0.5;
    float number = 3.1;
    for (int i = 0; i < 5; i++) {
        float seen = clamp(1.6 - 1.6 * number * wide, 0.0, 1.0);
        sum += weight * seen * (gate_noise(vec3(at * number + 13.0 * float(i), 9.0)) - 0.5);
        weight *= 0.62;
        number *= 2.3;
    }
    past += 1.5 * sum;
    return mix(smoothstep(-0.12, 0.12, past + 0.9 * grain), smoothstep(-0.8, 0.8, past), 0.3);
}

vec3 surface_pass(vec2 native) {
    vec3 middle = warp.centre.xyz;
    vec3 across = warp.across.xyz;
    vec3 up = warp.up.xyz;
    float radius = length(across);
    float wake = max(warp.centre.w, 0.0);
    float open = warp.across.w;
    float close = max(-warp.centre.w, 0.0);
    float clear = warp.up.w;
    float seconds = warp.frame.w;
    float lit = warp.fx.y;
    float swing = warp.fx.x;
    bool closed = (warp.colours.w & 8u) != 0u;
    // How near its film something passing through is, 1 in it.
    float near = float((warp.colours.z >> 16) & 255u) / 255.0;
    vec3 color = frame_at(native);
    vec3 normal = normalize(cross(across, up));
    vec3 ray = ray_at(native);
    float here = drawn_at(native);
    float facing = dot(ray, normal);
    // The side of the ring the eye is on, whichever way it looks.
    float side = dot(middle, normal) < 0.0 ? -1.0 : 1.0;
    float plane = abs(facing) > 1.0e-6 ? dot(middle, normal) / facing : -1.0;
    vec3 hit = ray * max(plane, 0.0) - middle;
    vec2 disc = plane > 0.0 ? vec2(dot(hit, across), dot(hit, up)) / (radius * radius) : vec2(9.0);
    float out_to = length(disc);
    vec2 way = disc / max(out_to, 1.0e-5);
    // A pixel, in the disc's units.
    float fine = 0.5 * (fwidth(disc.x) + fwidth(disc.y));
    vec3 to_rim = gate_rim(disc, closed);
    float inside = to_rim.z;
    // What lies behind the ring's plane: sharply where something stands in
    // the film, softly at the ring, whose own faces stay as drawn.
    float margin = radius * mix(0.12, 0.02, smoothstep(0.02, 0.14, inside));
    float behind = plane > 0.0 ? smoothstep(plane, plane + margin, here) : 0.0;
    // Closing winds the film up, its middle most, with all that shows in it.
    float turn = 1.3 * close * close * max(1.0 - out_to, 0.0);
    mat2 wind = mat2(cos(turn), sin(turn), -sin(turn), cos(turn));
    vec2 wound = wind * disc;
    // Where the film holds, and how far off its nearest edge is.
    vec3 hold = inside > 0.0 ? gate_hold(wound, open) : vec3(0.0, 0.0, -9.0);
    hold.xy = hold.xy * wind;
    float off = min(hold.z, inside);
    // The film; where there is none yet the air in the ring moves with it,
    // the harder the nearer the breach.
    vec3 film = inside > 0.0 ? gate_film(disc, seconds, warp.share.z, fine, warp.colours.xy, warp.colours.z)
                             : vec3(0.0);
    // The scenery behind drawn in toward the gate: round the ring each place
    // shows what lies farther out, the more the nearer the ring and the
    // farther behind it that is (up to about a radius), unevenly and
    // streaming in, nothing at `LENS_TO`, so the bend has no edge, and
    // nothing low down where the ring's own feet stand in the way. In
    // the ring the air swims and is drawn to the middle, before the breach
    // and in the film's tears. It looks no farther than halfway to the
    // picture's edge or to what stands in front: looking up to either, a
    // whole run of pixels would show the one place there, a smear.
    vec2 shift = vec2(0.0);
    if (inside > 0.0 && off <= 0.0) {
        float air = (open > 0.0 ? 1.0 : wake * wake) * max(1.0 - out_to * out_to, 0.0) * behind;
        shift = (0.22 * film.xy + 0.12 * disc) * air;
    } else if (inside <= 0.0 && out_to < LENS_TO && plane > 0.0) {
        float left = min(1.0 - (out_to - 1.0) / (LENS_TO - 1.0), 1.0);
        float deep = smoothstep(0.25 * radius, 1.2 * radius, here - plane);
        float stream = 0.75 + 0.5 * gate_noise(vec3(way * 1.8, 1.5 * out_to + 0.6 * seconds));
        shift = way * (warp.share.w * left * left * deep * stream
                       * (closed ? 1.0 : smoothstep(-0.55, -0.1, way.y)));
    }
    shift *= 1.0 - clear;
    if (dot(shift, shift) > 0.0) {
        vec3 place = middle + across * (disc.x + shift.x) + up * (disc.y + shift.y);
        vec2 toward = place.z > 0.0 ? native_of(place) - native : vec2(1.0e9);
        vec2 room = mix(native, warp.frame.xy - 1.0 - native, greaterThan(toward, vec2(0.0)))
            / max(abs(toward), vec2(1.0e-3));
        float blocked = clamp(0.5 * min(room.x, room.y), 0.0, 1.0);
        float room_for = 0.0;
        for (int step = 0; step < 8; step++) {
            float part = step == 0 ? blocked : 0.5 * (room_for + blocked);
            if (lens_clear(middle, across, up, disc + shift * part, 0.12 * radius)
                && lens_clear(middle, across, up, disc + 2.0 * shift * part, 0.12 * radius)) {
                room_for = part;
                if (step == 0) {
                    break;
                }
            } else {
                blocked = part;
            }
        }
        if (room_for > 0.0) {
            vec2 from_disc = disc + shift * room_for;
            color = frame_sharp(native_of(middle + across * from_disc.x + up * from_disc.y));
        }
    }
    // Its light on what stands round it, cold where it is the flash's, on
    // the colour drawn.
    vec3 glow = spill();
    vec3 sheds = mix(glow, GATE_COLD, float((warp.colours.w >> 16) & 255u) / 255.0);
    float light = warp.fx.z;
    vec3 at = ray * min(here, 1.0e7);
    vec3 face = facing_at(at);
    if (light > 0.0 && here < 1.0e8) {
        color += (color * 2.2 + 0.05) * sheds * light * falls_on(at, face, middle, warp.fx.w);
    }
    // The ground it stands on, where that is what is drawn, and how much of
    // the far world's lies over it.
    vec3 solid = vec3(dot(at - middle, across) / radius, dot(at - middle, up) / radius, dot(at - middle, normal) * side) / radius;
    vec2 steps = fwidth(solid.xz);
    float ground = -0.01 * float(warp.colours.z >> 25);
    float lies = (warp.colours.w & 4u) != 0u
        ? smoothstep(0.7, 0.9, dot(face, up) / radius)
            * (1.0 - smoothstep(0.06, 0.12, abs(solid.y - ground) - 0.2 * abs(solid.z)))
        : 0.0;
    float theirs = 1.0;
    vec3 ours = color;
    if (lies > 0.0 && solid.z > -0.7 && solid.z < 1.6 && abs(solid.x) < 1.2 && open > 0.0) {
        vec2 there = far_place(solid.xz * vec2(side, 1.0) * radius);
        float wide = sqrt(steps.x * steps.y) * radius;
        vec3 soil = ground_colour(there, wide);
        float grain = dot(soil, vec3(1.0)) / max(dot(ground_colour(there, tile_wide()), vec3(1.0)), 0.01) - 1.0;
        float drop = solid.y - (max(ground_at(there).x, fact(1).w) - fact(0).y) / radius;
        theirs = far_share(solid.xz, clamp(grain, -0.5, 0.5), max(steps.x, steps.y), smoothstep(0.08, 0.3, drop));
        if (ground_at(there).x < fact(1).w) {
            vec3 look = vec3(dot(ray, across) / radius * side, dot(ray, up) / radius, abs(facing)) / length(ray);
            soil = water_colour(there, far_way(look), wide, seconds);
        }
        // Past the opening's plane the window shows the rest; and none as
        // the eye goes round to the ring's other side.
        float before = inside > 0.0 ? 1.0 - smoothstep(0.15, 0.3, solid.z) : step(solid.z, 0.0);
        before *= smoothstep(0.0, 0.3 * radius, abs(dot(middle, normal))) * (1.0 - clear);
        color = mix(color, soil, theirs * lies * open * (1.0 - close) * before);
    }
    float hot = gate_hot(open, close);
    // The surface: the look goes on through the opening into the far world
    // from the place there it meets, bent by the film's slope and squeezed
    // where the film gathers, at the ring and round its tears; less from
    // afar, where the whole opening is narrower than a near look's bend. The
    // breach throws the film out and lets it swing back.
    float rim = inside > 0.0 ? gate_lip(disc, inside, seconds) : 0.0;
    float bead = exp(-max(hold.z, 0.0) / max(0.028, 2.0 * fine));
    vec3 through = middle + across * wound.x + up * wound.y;
    float gone = length(through);
    vec2 bend = (0.13 * film.xy + to_rim.xy * (0.5 * rim * rim) + hold.xy * (0.5 * bead * bead)
                 - way * (0.3 * swing * sin(3.14159 * min(out_to, 1.0))))
        * min(2.2 * radius / gone, 1.0);
    vec3 local = vec3(dot(through, across) / radius * side, dot(through, up) / radius,
                      abs(dot(through, normal))) / gone;
    local.xy += bend * vec2(side, 1.0) * local.z;
    local = normalize(local);
    // How wide a pixel looks there, squeezed as it is.
    float pixel = min(max(length(dFdx(local)), length(dFdy(local))), 0.1);
    if (behind > 0.0 && off > 0.0) {
        vec3 far = vec3(0.004, 0.008, 0.016);
        if ((warp.colours.w & 4u) != 0u && clear < 1.0) {
            vec2 stand = wound * vec2(side, 1.0) * radius;
            vec2 from = far_place(vec2(stand.x, 0.0));
            far = far_through(vec3(from.x, fact(0).y + stand.y, from.y), far_way(local), gone, pixel, seconds);
        }
        // What is passing through shows past the film too, swimming in it;
        // not the ring's own feet.
        if (near > 0.0) {
            vec2 seen = native_of(middle + across * (disc.x + 0.3 * bend.x) + up * (disc.y + 0.3 * bend.y));
            vec3 past = solid_at(seen, middle, across, up, normal * side);
            far = mix(far, frame_at(seen), smoothstep(0.0, 0.3, near) * step(0.0, past.z)
                * (1.0 - smoothstep(0.6, 0.8, past.z)) * smoothstep(0.1, 0.14, gate_rim(past.xy, closed).z)
                * (1.0 - smoothstep(0.36, 0.44, abs(past.x - gate_place(warp.colours.z).x)))
                * smoothstep(ground + 0.02, ground + 0.06, past.y));
        }
        // Its light wells up in the film; fresh from the breach, and as
        // something crosses, it floods out, its brightest no more than white.
        far = gate_welling(far, welling(), disc, film.z, seconds);
        far = max(far, 1.0 - pow(max(1.0 - far, 0.0), vec3(1.0 + 0.6 * max(lit - 1.0, 0.0))));
        // Clear, it is a thin film over this world once it has cooled, that
        // shimmers a pixel or two in it: the far one's light on it, the more
        // toward the ring and along the crests of its waves, and nothing the
        // darker for it.
        if (clear > 0.0) {
            vec3 past = color + frame_sharp(native + 8.0 * film.xy) - frame_at(native);
            float crests = 1.0 / max(1.0 + 0.2 * film.z, 0.3) - 1.0;
            past += max(1.0 - past, 0.0) * mix(glow, GATE_COLD, 0.4)
                * (0.13 + 0.45 * exp(-inside / 0.16) + 1.8 * clamp(crests, 0.0, 0.6));
            far = mix(far, past, clear);
        }
        far = gate_burning(far, hold.z, hot);
        // This world's ground runs on in under it, and the film runs out on
        // that.
        far = mix(far, ours, (1.0 - theirs) * lies);
        float lip = max(rim, bead);
        vec4 surface = gate_surface(far, disc, off, fine, film, lip, abs(facing) / length(ray),
                                    min(lit, 1.5), seconds);
        surface.rgb = mix(surface.rgb, far, clear);
        surface.a *= behind;
        color = mix(color, mix(far, surface.rgb, smoothstep(0.0, 0.25, disc.y - ground)), surface.a);
    }
    if (open > 0.0) {
        // Its light gathers in the line it meets what is passing along.
        // Ground that stands high in it draws the ring's lightning, which
        // crawls along where they meet.
        float within = smoothstep(0.03, 0.12, gate_rim(solid.xy, closed).z) * open;
        float earthed = float(warp.colours.w >> 24) / 255.0;
        float crackles = earthed * smoothstep(0.45, 0.8, gate_noise(vec3(solid.x * 7.0, seconds * 9.0, 3.0)));
        // No thinner than a pixel and a half there: `fine` is one's size on
        // the ring's plane, endless where the look runs along that.
        float thin = max(0.016, 1.5 * here * warp.frame.x / (warp.view.x * drawn_size().x * radius));
        float crawls = abs(solid.z + 0.16 * (gate_noise(vec3(solid.x * 9.0, seconds * 5.0, 21.0)) - 0.5));
        color += GATE_COLD * within * (1.1 * near * (1.0 - lies) * exp(-abs(solid.z) / thin)
                                       + crackles * (0.9 * exp(-crawls / thin) + 0.3 * exp(-crawls / 0.07)));
    }
    // Its edges burn as the breach drives them out, brighter in places, and
    // light the air ahead of them; as the film parts each is a wet bead that
    // the light from above catches, and burns a little again at the last.
    if (open > 0.0 && open < 1.0 && inside > 0.0) {
        float uneven = 0.35 + 1.3 * gate_noise(vec3(disc * 9.0 + 70.0, seconds * 11.0));
        float above = 0.5 + 0.5 * hold.y;
        float burns = max(hot, (0.08 + 0.5 * above * above) * (0.7 + 0.6 * close * close));
        float edge = hold.z / max(0.008, 1.5 * fine);
        color += (vec3(1.5) * exp(edge > 0.0 ? -edge : 2.0 * edge)
                  + glow * 0.6 * (hold.z > 0.0 ? exp(-hold.z / 0.05) : hot * exp(hold.z / 0.04)))
            * burns * uneven * behind;
    }
    // The rim's bloom outside it, narrow.
    if (open >= 1.0 && inside <= 0.0) {
        color += glow * 0.12 * lit * exp(inside / 0.045) * behind;
    }
    // The glow where the bolts meet, by how far the look passes from the
    // gate's middle: small and hot.
    float meet = float((warp.colours.w >> 8) & 255u) / 255.0;
    vec3 look = normalize(ray);
    if (meet > 0.0 && dot(look, middle) > 0.0) {
        float passes = length(cross(look, middle)) / radius;
        float wide = wake > 0.0 ? 0.03 + 0.09 * wake : 0.12;
        float seen = smoothstep(middle.z - radius, middle.z - 0.5 * radius, here);
        float core = passes / wide;
        // A point of light, falling off all the way: no disc.
        color += (vec3(1.8) * exp(-2.4 * core) + GATE_COLD * 0.3 * exp(-0.6 * core)) * meet * seen;
    }
    return color;
}

vec3 feet_pass(vec2 native) {
    vec3 color = frame_at(native);
    vec3 at = ray_at(native) * min(drawn_at(native), 1.0e7);
    vec3 face = facing_at(at);
    vec4 lamps[4] = vec4[](warp.centre, warp.across, warp.up, warp.fx);
    float light = 0.0;
    for (int i = 0; i < 4; i++) {
        light += lamps[i].w * falls_on(at, face, lamps[i].xyz, warp.share.z);
    }
    return color + (color * 1.6 + 0.04) * GATE_COLD * light;
}

vec3 jolt_pass(vec2 native) {
    vec3 middle = warp.centre.xyz;
    float radius = warp.share.z;
    vec2 size = warp.frame.xy;
    vec2 toward = middle.z > 0.25 * radius ? clamp(native_of(middle), -0.5 * size, 1.5 * size)
                                           : 0.5 * size;
    // The view yanked toward the gate, and shaken.
    vec2 from = toward + (native - toward) / (1.0 + warp.across.w) + warp.fx.xy * size.x;
    // The shocks: the air bent as each passes, harder in some places than in
    // others. Only what lies behind it shows it: lit or darkened, however
    // little, its front is a circle drawn on the view.
    vec3 look = normalize(ray_at(from));
    float along = dot(middle, look);
    vec3 aside = look * along - middle;
    float passes = length(aside);
    for (int i = 0; i < 3; i++) {
        float strength = warp.up[i];
        strength *= 0.35 + 1.1 * gate_noise(aside / max(passes, 1.0) * 2.3 + 50.0 + 9.0 * float(i));
        float off = passes - warp.across[i];
        float band = 0.22 * radius;
        if (strength > 0.0 && along > 0.0 && abs(off) < band) {
            float in_band = 1.0 - abs(off) / band;
            in_band = in_band * in_band * (3.0 - 2.0 * in_band);
            from = toward + (from - toward) / (1.0 + 0.07 * strength * in_band);
        }
    }
    vec3 color = frame_at(from);
    // The flash: round the gate, not over the whole view.
    float round_gate = along > 0.0 ? passes / (1.5 * radius) : 9.0;
    return color + vec3(0.9, 0.95, 1.0) * warp.centre.w * exp(-round_gate * round_gate);
}

void main() {
    vec2 native = gl_FragCoord.xy / drawn_size() * warp.frame.xy - 0.5;
    uint which = warp.colours.w;
    vec3 color = (which & 1u) != 0u ? jolt_pass(native)
        : (which & 16u) != 0u ? feet_pass(native) : surface_pass(native);
    o_color = vec4(min(color, vec3(1.0)), texelFetch(frame_image, ivec2(gl_FragCoord.xy), 0).a);
}
