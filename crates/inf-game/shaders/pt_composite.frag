#version 450
// The traced world into the frame's target, with its depth, so the raster's
// later draws (blended effects, the HUD) land over and behind it as they
// would over retail's world. The colour is the resolve's, at the render
// size, or an upscaler's at the display's; the depth is the display's. The
// mist lies over both, read from its grid at each pixel's depth; where the
// tracer met nothing it lies over the raster's sky (retail's backdrop and
// clear colour, drawn before the world), which the blend keeps behind it.
// The painted sky takes no clouds of ours: the hybrid of 2026-10-22, clouds
// over the painting's open top, seamed against it (the sky plan). The
// modern sky's clouds also lie over the world wherever it lies beyond them:
// a peak in their layer, or the view from a flight into one.
// Over both falls the modern sky's snow or rain (pt_weather.glsl), and over
// that lie the fields of energy across the active warpgates, under the
// raster's arcs, and the struck crystals' little lightning arcs.
// With the eye under the water (the remastered camera) the view is the
// water's instead (under_water_view).
#extension GL_EXT_scalar_block_layout : require
#extension GL_GOOGLE_include_directive : require

#define FRAME_BINDING 3
#include "pt_frame.glsl"
#include "pt_sky.glsl"
#include "pt_weather.glsl"

layout(set = 0, binding = 0) uniform sampler2D color_image;
layout(set = 0, binding = 1) uniform sampler2D depth_image;
// The mist along the view: its light so far, and how much still shows, at
// the far end of each slice.
layout(set = 0, binding = 2) uniform sampler2D mist;
// The modern sky's clouds along the view, at a quarter of its size: their
// light, and how much of the sky behind shows (pt_sky_clouds.comp pass 0).
layout(set = 0, binding = 4) uniform sampler2D sky_clouds;
// Where along the view they lie (pt_sky.glsl's clouds_before).
layout(set = 0, binding = 5) uniform sampler2D sky_clouds_away;
// Retail's sky art the modern sky keeps, at the render size (the resolve's).
layout(set = 0, binding = 7) uniform sampler2D sky_art;
layout(location = 0) in vec2 v_texture;
layout(location = 0) out vec4 o_color;

// How hard the edged look's blend leans toward the view's cloud pixels as
// clear as the edge (clouds_laid): e to the minus this per whole difference.
const float CLOUD_EDGE_LEAN = 6.0;

// What the modern sky's clouds leave of a light `along` the view through
// this pixel (a gate's field, a struck crystal's arcs), as of the world
// there (clouds_before): none of them over the view under the water.
float cloud_shows(float along) {
    if (frame.sky_modern < 0.5 || frame.eye_under > 0.5) {
        return 1.0;
    }
    vec4 clouds = textureLod(sky_clouds, v_texture, 0.0);
    return clouds.a < 1.0
        ? clouds_before(clouds, textureLod(sky_clouds_away, v_texture, 0.0), along, 0.0).a
        : 1.0;
}
#define ARC_SHOWS(along) cloud_shows(along)

// The edged look's clouds at this pixel (pt_sky.glsl's CLOUD_LOOK 4), before
// a surface `reach` along the view (`sky`: none; `beyond` as clouds_before's),
// and how far their light lies (`away`, in CLOUD_DISTANCE_UNIT). The view's
// clouds are marched at a fraction of the display's size: each of the four
// nearest of its pixels is first laid before this pixel's own surface, then
// they are blended, so a ridge cuts the clouds behind it at the display's
// sharpness (blending where they lie first drew a halo along it). And the
// blend leans toward the pixels as clear as the clouds' edge here, steepened
// within what the four hold, so the edge is narrower than their spacing and
// overshoots nothing.
vec4 clouds_laid(float reach, float beyond, bool sky, out float away) {
    ivec2 size = textureSize(sky_clouds, 0);
    vec2 at = v_texture * vec2(size) - 0.5;
    ivec2 corner = ivec2(floor(at));
    vec2 f = at - vec2(corner);
    vec4 each[4];
    float far[4];
    vec4 share = vec4((1.0 - f.x) * (1.0 - f.y), f.x * (1.0 - f.y), (1.0 - f.x) * f.y, f.x * f.y);
    float mean = 0.0;
    float low = 1.0;
    float high = 0.0;
    for (int i = 0; i < 4; i++) {
        ivec2 tap = clamp(corner + ivec2(i & 1, i >> 1), ivec2(0), size - 1);
        vec4 clouds = texelFetch(sky_clouds, tap, 0);
        vec4 placed = texelFetch(sky_clouds_away, tap, 0);
        each[i] = sky ? clouds : clouds_before(clouds, placed, reach, beyond);
        far[i] = placed.a;
        mean += share[i] * each[i].a;
        low = min(low, each[i].a);
        high = max(high, each[i].a);
    }
    float edge = low + (high - low) * smoothstep(0.1, 0.9, (mean - low) / max(high - low, 1.0e-4));
    vec4 laid = vec4(0.0);
    away = 0.0;
    float shares = 0.0;
    for (int i = 0; i < 4; i++) {
        float w = share[i] * exp(-CLOUD_EDGE_LEAN * abs(each[i].a - edge)) + 1.0e-5;
        laid += w * each[i];
        away += w * far[i];
        shares += w;
    }
    away /= shares;
    return laid / shares;
}

#include "pt_arcs.glsl"

// Value noise in two dimensions, 0 to 1, wrapping every `period` cells
// across its first coordinate (round the field).
float field_noise(vec2 p, float period) {
    vec2 cell = floor(p);
    vec2 f = p - cell;
    f = f * f * (3.0 - 2.0 * f);
    float n[4];
    for (int k = 0; k < 4; k++) {
        vec2 corner = cell + vec2(k & 1, k >> 1);
        corner.x = mod(corner.x, period);
        n[k] = float(field_hash(uint(int(corner.x) + 4096)
                                + field_hash(uint(int(corner.y) + 4096))) >> 8) / 16777216.0;
    }
    return mix(mix(n[0], n[1], f.x), mix(n[2], n[3], f.x), f.y);
}

// The fields of energy across the active warpgates along the view through
// this pixel, in front of the world's `reach` (view depth), premultiplied:
// a sheet that swirls round a bright middle and brightens at its rim.
vec4 fields_along(float reach) {
    vec4 light = vec4(0.0);
    if (frame.thermal > 0.5) {
        return light;
    }
    vec3 direction = native_direction(v_texture * frame.native - 0.5);
    float time = frame.water_clock / 50.0;
    for (int i = 0; i < int(frame.field_count); i++) {
        Field field = frame.fields[i];
        vec3 normal = cross(field.across, field.up);
        float facing = dot(direction, normal);
        if (abs(facing) < 1.0e-6) {
            continue;
        }
        float t = dot(field.centre, normal) / facing;
        vec3 point = direction * t;
        if (t <= frame.near || dot(point, frame.forward) >= reach) {
            continue;
        }
        vec3 offset = point - field.centre;
        vec2 at = vec2(dot(offset, field.across) / dot(field.across, field.across),
                       dot(offset, field.up) / dot(field.up, field.up));
        float s = length(at);
        if (s >= 1.0) {
            continue;
        }
        // Bands swirling round the middle, turning faster near it.
        float turn = atan(at.y, at.x) / 6.28318530718 + 0.5;
        float swirl = field_noise(vec2(turn * 12.0 + time * (0.6 + 0.8 * (1.0 - s)) + s * 3.0,
                                       s * 6.0 - time * 1.3), 12.0);
        float fine = field_noise(vec2(turn * 32.0 - time * 1.7, s * 16.0 + time * 2.1), 32.0);
        // Thin bright filaments where the noise crosses its middle.
        float filament = pow(1.0 - abs(2.0 * swirl - 1.0), 4.0);
        float flicker = 0.85 + 0.15 * sin(time * 31.0 + float(i) * 2.0);
        float core = exp(-s * s * 7.0);
        float rim = smoothstep(0.6, 0.85, s) * (1.0 - smoothstep(0.85, 1.0, s));
        float energy = (0.12 + 0.9 * filament + 0.25 * fine * fine) * (1.0 - 0.5 * s)
            + 1.0 * core + 0.25 * rim;
        float alpha = clamp(energy * field.strength * flicker, 0.0, 0.9)
            * (1.0 - smoothstep(0.7, 1.0, s)) * cloud_shows(t);
        vec3 color = mix(field.color, vec3(1.0), 0.6 * core);
        light = vec4(light.rgb + (1.0 - light.a) * color * alpha,
                     light.a + (1.0 - light.a) * alpha);
    }
    return light;
}

// The air over the power transformers' plasma cores shimmers (scene_plasma.rs's
// heat): where the view through this pixel passes near a core or over it,
// and the world it meets lies beyond, the world shows from a little aside,
// in waves rising up through the air. Only the traced world moves: the core
// itself, redrawn after, stays put. How far the colour's coordinates move,
// and in `beyond` the view depth past which what they then meet must lie.
// The air reaches HEAT_REACH half-widths from the core and HEAT_LIFT of its
// length over it; it moves the world up to HEAT_SWAY half-widths there.
const float HEAT_REACH = 3.5;
const float HEAT_LIFT = 0.6;
const float HEAT_SWAY = 0.08;
vec2 heat_shimmer(vec3 view, float reach, out float beyond) {
    vec2 moved = vec2(0.0);
    beyond = 0.0;
    float facing = dot(view, frame.forward);
    for (int i = 0; i < int(frame.heat_count); i++) {
        vec4 a = frame.heat[2 * i];
        vec4 b = frame.heat[2 * i + 1];
        vec3 low = a.y < b.y ? a.xyz : b.xyz;
        vec3 high = a.y < b.y ? b.xyz : a.xyz;
        vec3 axis = high - low + vec3(0.0, HEAT_LIFT * distance(low, high), 0.0);
        float air = HEAT_REACH * a.w;
        // Where the view passes nearest the air's axis.
        float along_axis = dot(axis, view);
        float square = dot(axis, axis);
        float s = clamp((along_axis * dot(view, low) - dot(axis, low))
                            / max(square - along_axis * along_axis, 1.0e-3),
                        0.0, 1.0);
        vec3 point = low + s * axis;
        float t = max(dot(point, view), frame.near);
        float off = distance(point, t * view);
        float depth = t * facing;
        if (off >= air || reach <= depth) {
            continue;
        }
        float strength = (1.0 - smoothstep(0.3 * air, air, off))
            * smoothstep(0.0, 0.1, s) * (1.0 - smoothstep(0.5, 1.0, s))
            * smoothstep(depth, depth + air, reach);
        // Waves rising through it, whole cycles of the plasma's period.
        float height = s * sqrt(square);
        float phase = b.w;
        float slow = sin(6.28318530718 * (height / 60.0 - 150.0 * frame.heat_clock + phase));
        float fine = sin(6.28318530718 * (height / 26.0 - 230.0 * frame.heat_clock
                                          + 1.7 * phase + 0.5 * off / air));
        vec2 sway = vec2(0.65 * slow + 0.35 * fine, 0.3 * fine) * (HEAT_SWAY * a.w * strength);
        moved += sway * frame.focal / depth / frame.native;
        beyond = max(beyond, depth);
    }
    return moved;
}

// Port option, the remastered camera under the water: V2000's wobble
// (software_frame.rs's WetFrame, from its retail underwater projectors),
// each point moved round a small circle two pixels of a 480-line view
// across, its phase turning once every 128 clock ticks and once every 64
// such pixels along the diagonal: the texel of `image` shown at `uv`, as
// retail's, a whole pixel's (of the image's), never a blend of several, so
// the view stays sharp. Here, after the temporal passes and the upscalers,
// neither smears it; the HUD comes after.
ivec2 wobbled(vec2 uv, ivec2 size) {
    vec2 lines = vec2(480.0 * frame.display.x / max(frame.display.y, 1.0), 480.0);
    vec2 at = uv * lines;
    float phase = 6.28318530718 * (frame.water_clock + 2.0 * (at.x + at.y)) / 128.0;
    vec2 moved = round(2.0 * vec2(cos(phase), sin(phase)) / lines * vec2(size));
    return clamp(ivec2(uv * vec2(size)) - ivec2(moved), ivec2(0), size - 1);
}

// The view with the eye under the water: no sky, cloud, weather or air. A
// view that met nothing is the water's (the resolve laid it); the grid
// holds the sun's light the water scatters along the view
// (pt_fog_inject.comp), added in linear light; the whole view wobbles. The
// fields and arcs lie over it unwobbled, and so does the depth the
// raster's later draws, unwobbled too, are tested against.
void under_water_view() {
    ivec2 shown_at = wobbled(v_texture, textureSize(color_image, 0));
    vec2 uv = (vec2(shown_at) + 0.5) / vec2(textureSize(color_image, 0));
    ivec2 depth_size = textureSize(depth_image, 0);
    float depth = texelFetch(depth_image, clamp(ivec2(uv * vec2(depth_size)), ivec2(0),
                                                depth_size - 1), 0).r;
    float z = depth >= 1.0 ? frame.volume_far : depth_distance(depth);
    float slice = depth_slice(z, frame.volume_far);
    vec3 sun = mix(vec3(0.0), sample_volume(mist, uv, slice - 0.5).rgb, clamp(slice, 0.0, 1.0));
    vec3 traced = texelFetch(color_image, shown_at, 0).rgb;
    vec3 color = frame.guides > 0.5 ? traced : from_transport(traced);
    vec3 seen = to_srgb(max(color, vec3(0.0)) + sun);
    float here = texture(depth_image, v_texture).r;
    vec4 field = fields_along(depth_distance(here));
    vec3 view = native_direction(v_texture * frame.native - 0.5);
    vec3 arcs = frame.spark_count > 0.5
        ? crystal_arcs(view, depth_distance(here) / max(dot(view, frame.forward), 1.0e-3))
        : vec3(0.0);
    vec3 shown = field.rgb + (1.0 - field.a) * (seen + arcs);
    o_color = vec4(to_srgb(tonemap(to_linear(shown))), 1.0);
    gl_FragDepth = here;
}

void main() {
    if (frame.eye_under > 0.5) {
        under_water_view();
        return;
    }
    float depth = texture(depth_image, v_texture).r;
    bool sky = depth >= 1.0;
    vec4 field = fields_along(sky ? 1.0e9 : depth_distance(depth));
    vec3 view = native_direction(v_texture * frame.native - 0.5);
    vec3 arcs = frame.spark_count > 0.5
        ? crystal_arcs(view, sky ? 1.0e9 : depth_distance(depth) / max(dot(view, frame.forward), 1.0e-3))
        : vec3(0.0);
    // Below the horizon the sky shows only where the rays' reach ends short
    // of the ground (an eye high up, above the fog's top), and the ground
    // there would lie past 1.6 F, gone into the fog's colour: so the sky
    // behind the clouds there takes that colour, as the ground beside it
    // does, its edge one pixel soft.
    float pixel_rise = fwidth(view.y);
    float below = sky && frame.distance_fog > 0.5
        ? clamp(0.5 - view.y / max(pixel_rise, 1.0e-6), 0.0, 1.0)
        : 0.0;
    vec4 fog = vec4(0.0, 0.0, 0.0, 1.0);
    bool misted = frame.mist_density > 0.0 || frame.distance_fog > 0.5 || frame.drift_density > 0.0;
    if (misted) {
        float z = sky ? frame.volume_far : depth_distance(depth);
        // Slice k's value lies at its far end, at slice coordinate k + 1.
        float slice = depth_slice(z, frame.volume_far);
        fog = sample_volume(mist, v_texture, slice - 0.5);
        fog = mix(vec4(0.0, 0.0, 0.0, 1.0), fog, clamp(slice, 0.0, 1.0));
    } else if (sky && frame.sky_modern < 0.5 && field.a <= 0.0 && arcs == vec3(0.0)) {
        discard;
    }
    if (sky && frame.sky_modern < 0.5) {
        // Blended: the mist's light, and the sky through what still shows;
        // the painted sky takes only its tuned share of the mist.
        fog = mix(vec4(0.0, 0.0, 0.0, 1.0), fog, frame.mist_sky);
        // The field over the mist over the sky behind, or below the
        // horizon the fog's colour.
        vec3 behind = fog_colour(fog) * (fog.a * below);
        o_color = vec4(field.rgb + (1.0 - field.a) * (fog.rgb + behind) + arcs,
                       1.0 - (1.0 - field.a) * fog.a * (1.0 - below));
        gl_FragDepth = 1.0;
        return;
    }
    if (sky) {
        // The modern sky takes the same share of the mist as the painted:
        // the whole of it veiled dark clouds in the world's fog colour.
        fog = mix(vec4(0.0, 0.0, 0.0, 1.0), fog, frame.mist_sky);
    }
    // The air over a plasma core shimmers: the world beyond it shows from a
    // little aside, where what shows there lies beyond the air too.
    vec2 shown_at = v_texture;
    if (frame.heat_count > 0.5) {
        float beyond;
        vec2 moved = heat_shimmer(view, sky ? 1.0e9 : depth_distance(depth), beyond);
        if (moved != vec2(0.0)) {
            float there = texture(depth_image, v_texture + moved).r;
            shown_at = there >= 1.0 || depth_distance(there) > beyond ? v_texture + moved : v_texture;
        }
    }
    // The resolve's light (the upscaler's, the anti-aliasing's), back to
    // retail's tones, uncapped, for the work below, which is tuned in them.
    vec3 traced = texture(color_image, shown_at).rgb;
    vec3 color = to_srgb(frame.guides > 0.5 ? traced : from_transport(traced));
    if (sky && frame.thermal < 0.5) {
        // The sky without its clouds, which the resolve laid in the colour
        // for the upscaler's edges alone: the gradient here, the art where
        // the render's jittered pixels caught it.
        color = sky_gradient(view, frame.sky_disc)
            + texture(sky_art, shown_at - frame.jitter / frame.target).rgb;
    }
    // A flash of lightning briefly lights everything a little, in its
    // colour (the trace lights what faces it).
    vec4 flash = lightning_flash();
    vec3 flashed = frame.lightning_color * (flash.w * frame.lightning_light);
    color += (color * 0.4 + 0.03) * flashed;
    color = max(color, vec3(0.0));
    // The world's pixels come with the mist and the fade past the fog's end
    // already laid, each at its own depth (pt_resolve.comp), before an
    // upscaler blended them; infrared vision's do not.
    bool aired = !sky && frame.thermal < 0.5;
    vec3 seen = aired ? color : color * fog.a + fog.rgb;
    // The world's distance from the eye along the view, as the fog counts.
    float reach = sky ? 1.0e9
                      : depth_distance(depth) / max(dot(view, frame.forward), 1.0e-3);
    float beyond = 0.0;
    if (!sky && frame.distance_fog > 0.5) {
        // Past the fog's end what still shows (ground and hills above the
        // fog's top) fades out by 1.6 times it, into the fog's own colour
        // along the view, as retail's far terrain fades into its far
        // colour: the world's 65,536-unit wrap never shows its repeats.
        beyond = smoothstep(frame.fog_end, 1.6 * frame.fog_end, reach);
        seen = aired ? seen : mix(seen, fog_colour(fog), beyond);
    }
    // The sky below the horizon takes the fog's colour, as the ground
    // beside it does (`below`).
    seen = mix(seen, fog_colour(fog), below);
    if (!sky && frame.precip_kind > 1.5 && frame.precip_kind < 2.5) {
        // The drops striking the ground near the eye, lit as the rain is.
        vec3 toward = native_direction(v_texture * frame.native - 0.5);
        float along = depth_distance(depth) / max(dot(toward, frame.forward), 1.0e-3);
        vec3 point = toward * along;
        vec3 facing = cross(dFdx(point), dFdy(point));
        float up = abs(facing.y) / max(length(facing), 1.0e-6);
        float splash = drop_splashes(point, up, along);
        if (splash > 0.0) {
            vec3 light = min((frame.ambient * 2.0 + frame.sun_color * 0.5) * frame.precip_color,
                             vec3(1.0));
            seen += light * (0.55 * splash * fog.a);
        }
    }
    // The whole modern sky's clouds, at the display's size, the upscaler
    // never having seen them drift: over the traced sky (the gradient with
    // the art the world keeps) all of them, over the world the share that
    // lies nearer, the world faded into the fog taking them as the sky
    // does, so they meet the far skyline without a seam (laid before the
    // mist and the fade, both wiped them there). They are lit by a flash,
    // and veiled by the sky's share of the mist as far as they lie, so a
    // flight through one sees it, not the haze beyond.
    vec4 clouds = frame.sky_modern > 0.5 ? texture(sky_clouds, v_texture)
                                         : vec4(0.0, 0.0, 0.0, 1.0);
    if (clouds.a < 1.0) {
        float away;
        vec4 before;
        if (frame.cloud_look > 3.5) {
            before = clouds_laid(reach, beyond, sky, away);
        } else {
            vec4 placed = texture(sky_clouds_away, v_texture);
            before = sky ? clouds : clouds_before(clouds, placed, reach, beyond);
            away = placed.a;
        }
        vec4 veil = vec4(0.0, 0.0, 0.0, 1.0);
        if (misted) {
            float z = min(min(away * CLOUD_DISTANCE_UNIT, reach) * dot(view, frame.forward),
                          frame.volume_far);
            float slice = depth_slice(z, frame.volume_far);
            veil = mix(veil, sample_volume(mist, v_texture, slice - 0.5),
                       clamp(slice, 0.0, 1.0) * frame.mist_sky);
        }
        vec3 light = before.rgb + (before.rgb * 0.4 + 0.03 * (1.0 - before.a)) * flashed;
        seen = seen * before.a + light * veil.a + veil.rgb * (1.0 - before.a);
    }
    // A near strike's bolt shows under the clouds.
    if (sky && flash.w > 0.0) {
        seen += lightning_bolt(view) * fog.a;
    }
    if (frame.precip_kind > 0.5) {
        vec3 direction = native_direction(v_texture * frame.native - 0.5);
        float along = sky ? 1.0e9
                          : depth_distance(depth) / max(dot(direction, frame.forward), 1.0e-3);
        vec4 fall = precipitation(direction, along);
        seen = seen * (1.0 - fall.a) + fall.rgb;
    }
    vec3 shown = field.rgb + (1.0 - field.a) * (seen + arcs * fog.a);
    // Into the frame: light past retail's full brightness rolls off to white
    // (the tonemap); infrared vision's grey stays as the camera made it, with a sensor's
    // grain: each output pixel's own, new each frame, a few levels of 255.
    if (frame.thermal > 0.5) {
        uint seed = field_hash(uint(gl_FragCoord.x) + field_hash(uint(gl_FragCoord.y)
                               + field_hash(uint(frame.frame_index))));
        float grain = (float(seed >> 8) / 16777216.0 - 0.5) * (6.0 / 255.0);
        shown = clamp(shown + grain, 0.0, 1.0);
    }
    o_color = vec4(frame.thermal > 0.5 ? shown : to_srgb(tonemap(to_linear(shown))), 1.0);
    gl_FragDepth = depth;
}
