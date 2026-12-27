//! Port option, under Vulkan: how far a model reaches from its origin, with
//! the models it carries, where the extent its file records (which retail's
//! draws test against the view) falls short, and how far the light the
//! tracer takes from its glowing parts shines. For what the view's draws
//! leave out though it reaches the picture (`world_scene`'s `left_out`). And
//! how far the eye is past a model's own box.

use inf_formats::{ModelEntry, ModelInstructionKind, ModelProgram};

use crate::{
    fast_hash::FastMap,
    menu::MenuBasis,
    model_context::ModelTransform,
    modern_tuning::{self, ModernTuning},
    render_resources::{
        RenderResourceData, RenderResourceKind, RenderResourceRequest, RenderResources,
    },
};

/// A model's own corners past twice its recorded extent and this (world
/// units) are placeholders its program replaces before a face takes them (a
/// sandbag's stands 32,400 off).
const PLACEHOLDERS_PAST: f32 = 400.0;

/// How deep the models a model carries are followed.
const CARRIED_DEEP: u8 = 8;

/// How far a model reaches from its origin, in world units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ModelReach {
    /// To its farthest corner, or that of a model it carries.
    pub farthest: f32,
    /// The box of its own corners along its own axes: the least, the most.
    pub own: [[f32; 3]; 2],
    /// How far its light shines past `farthest`, 0 if nothing of it glows.
    pub light: f32,
    /// The tuning keeps scenery of it traced all round the eye
    /// ([`modern_tuning::MaterialTuning::outside`]).
    pub kept_outside: bool,
}

/// Each model's reach by its H8 slot, measured when first asked for, and
/// again under another tuning, which says what glows.
#[derive(Debug, Default)]
pub struct ModelReaches {
    measured: FastMap<u16, ModelReach>,
    tuning: u32,
}

impl ModelReaches {
    /// The reach of the model in `slot`: none for one not resident.
    pub(crate) fn of(&mut self, resources: RenderResources<'_>, slot: u16) -> ModelReach {
        let tuning = modern_tuning::times_laid();
        if self.tuning != tuning {
            self.measured.clear();
            self.tuning = tuning;
        }
        *self
            .measured
            .entry(slot)
            .or_insert_with(|| measure(resources, &modern_tuning::current(), slot, CARRIED_DEEP))
    }
}

/// `model`'s own corners, but for the placeholders.
fn own_corners(model: &ModelEntry) -> impl Iterator<Item = [f32; 3]> + '_ {
    let most = 2.0 * model.header.visibility_extent as f32 + PLACEHOLDERS_PAST;
    let corners = model.vertices.iter();
    corners
        .map(|corner| [corner.x, corner.y, corner.z].map(f32::from))
        .filter(move |corner| length(*corner) <= most)
}

fn length(point: [f32; 3]) -> f32 {
    point.iter().map(|axis| axis * axis).sum::<f32>().sqrt()
}

/// The box of `model`'s own corners along its own axes: the least, the most.
/// Every corner has its mirror across the model's X.
fn own_box(model: &ModelEntry) -> [[f32; 3]; 2] {
    own_corners(model).fold([[0.0; 3]; 2], |[least, most], [x, y, z]| {
        [
            [least[0].min(-x.abs()), least[1].min(y), least[2].min(z)],
            [most[0].max(x.abs()), most[1].max(y), most[2].max(z)],
        ]
    })
}

/// Whether the eye is in the box `own` of a model that stands `at` from it,
/// its axes the rows of `basis`.
pub(crate) fn holds_eye(own: [[f32; 3]; 2], at: [f32; 3], basis: &MenuBasis) -> bool {
    past_box(own, at, basis) <= 0.0
}

/// How far the eye is past that box, along whichever axis it is farthest
/// out: 0 in it.
fn past_box([least, most]: [[f32; 3]; 2], at: [f32; 3], basis: &MenuBasis) -> f32 {
    (0..3).fold(0.0, |past, axis| {
        let along: f32 = (0..3)
            .map(|k| -at[k] * f32::from_bits(basis.words[1 + axis * 3 + k]))
            .sum();
        past.max(least[axis] - along).max(along - most[axis])
    })
}

/// How far the eye is past the box of `model`'s own corners, 0 in it and
/// infinite where the model is nowhere near.
pub(crate) fn eye_past(model: &ModelEntry, transform: &ModelTransform) -> f32 {
    let at = transform.view_position.map(|axis| axis as f32);
    let most = 2.0 * model.header.visibility_extent as f32 + PLACEHOLDERS_PAST;
    // Farther off no box of such corners reaches: most models end here.
    if length(at) > 2.0 * most {
        return f32::INFINITY;
    }
    past_box(own_box(model), at, &transform.view_basis)
}

fn measure(
    resources: RenderResources<'_>,
    tuning: &ModernTuning,
    slot: u16,
    deep: u8,
) -> ModelReach {
    let request = RenderResourceRequest {
        kind: RenderResourceKind::Model,
        argument: i32::from(slot),
    };
    let Ok(RenderResourceData::Model(model)) =
        resources.resolve(request).map(|resource| resource.data)
    else {
        return ModelReach::default();
    };
    let extent = model.header.visibility_extent as f32;
    let mut reach = ModelReach {
        farthest: own_corners(model).map(length).fold(extent, f32::max),
        own: own_box(model),
        ..ModelReach::default()
    };
    if let Some(name) = resources.model_name(slot) {
        reach.light = tuning.materials().glow_reach_of(&name);
        reach.kept_outside = tuning.materials().kept_outside(&name);
    }
    if deep > 0 {
        let mut carried = Vec::new();
        carried_by(&model.program, &mut carried);
        let mut past = 0.0_f32;
        for slot in carried {
            let part = measure(resources, tuning, slot, deep - 1);
            past = past.max(part.farthest);
            reach.light = reach.light.max(part.light);
        }
        // Each hangs on one of its corners.
        reach.farthest += past;
    }
    reach
}

/// The models `program` places, each at one of its model's corners.
fn carried_by(program: &ModelProgram, carried: &mut Vec<u16>) {
    for instruction in &program.instructions {
        match &instruction.kind {
            ModelInstructionKind::ModelInstance(instance) => {
                if let Ok(slot) = u16::try_from(instance.model.raw()) {
                    if !carried.contains(&slot) {
                        carried.push(slot);
                    }
                }
            }
            ModelInstructionKind::NestedProgram(nested) => carried_by(&nested.program, carried),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The eye is in a hangar's box or out of it as the hangar stands and is
    /// turned: 300 along its length it is inside, 300 across it is not.
    #[test]
    fn the_eye_is_in_a_models_box_along_its_own_axes() {
        let own = [[-100.0, 0.0, -400.0], [100.0, 200.0, 400.0]];
        let mut turned = MenuBasis::INITIAL;
        let axes = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0_f32]];
        for (word, axis) in turned.words[1..].iter_mut().zip(axes.concat()) {
            *word = axis.to_bits();
        }
        let holds = |at, basis| holds_eye(own, at, basis);
        assert!(holds([0.0, -50.0, 300.0], &MenuBasis::INITIAL));
        assert!(!holds([300.0, -50.0, 0.0], &MenuBasis::INITIAL));
        assert!(holds([300.0, -50.0, 0.0], &turned) && !holds([0.0, -50.0, 300.0], &turned));
        assert!(
            !holds([0.0, 50.0, 0.0], &MenuBasis::INITIAL),
            "under its floor"
        );
        let past = past_box(own, [130.0, 20.0, 0.0], &MenuBasis::INITIAL);
        assert_eq!(past, 30.0, "beside it, and a little under its floor");
    }
}
