// A shaft of light's colour (a barrier's beam) from its sprite's, in the
// frame's tones. Its layers are screened one over the other (vk_device.rs's
// graphics_pipeline), which adds less over a bright sky or sand than
// retail's plain sum did: brighter and more saturated it stands out there as
// that did, in the hue its world gives it.
const float SHAFT_GAIN = 1.6;
const float SHAFT_COLOUR = 1.35;

vec3 shaft_light(vec3 sprite) {
    vec3 light = sprite * SHAFT_GAIN;
    float grey = dot(light, vec3(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3(grey), light, SHAFT_COLOUR), 0.0, 1.0);
}
