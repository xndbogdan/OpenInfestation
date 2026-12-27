//! What the director ([`crate::director`]) does to a level's objects by
//! hand. No native code does any of it.

use inf_formats::native_basis::{orient_from_forward, NativeBasis, NativeBasisMath, RotationPlane};

use super::{ObjectArena, ObjectClass, ObjectError, ObjectId, ObjectList, ObjectNodeKind};

impl ObjectArena {
    /// Every object not on its way out, the first made first.
    pub(crate) fn standing_objects(&self) -> impl Iterator<Item = ObjectId> + '_ {
        let nodes = self.list(ObjectList::Parking).iter();
        nodes
            .filter(|node| node.kind == ObjectNodeKind::Lifecycle)
            .map(|node| node.object)
    }

    /// The kind of an object (an actor's own) and its model's number.
    pub(crate) fn kind_and_model(
        &self,
        object: ObjectId,
    ) -> Result<(String, Option<u16>), ObjectError> {
        let mut state = self.object(object)?.clone();
        let kind = match &state.class {
            ObjectClass::Actor(actor) => format!("{:?}", actor.extension),
            class => format!("{class:?}"),
        };
        let name = kind.split(|letter: char| !letter.is_alphanumeric()).next();
        let model = super::visual::visual_parts(&mut state).map(|(_, visual)| visual.model_word);
        Ok((
            name.unwrap_or_default().to_owned(),
            model.filter(|model| *model != u16::MAX),
        ))
    }

    /// Put an object somewhere else and turn it to a heading, as a placement
    /// has them.
    pub(crate) fn put_object(
        &mut self,
        object: ObjectId,
        at: Option<[u16; 3]>,
        heading: Option<u16>,
        math: &NativeBasisMath,
    ) -> Result<(), ObjectError> {
        if let Some(heading) = heading {
            let basis = &mut self.rotating_visual_mut(object)?.basis;
            *basis = NativeBasis::INITIAL;
            math.rotate_in_plane(basis, i32::from(heading as i16), RotationPlane::Xz);
        }
        if at.is_some() {
            self.owned_mut(object)?.state.base.position_words = at;
        }
        Ok(())
    }

    /// The world's camera where the director has it, looking along a unit
    /// vector, until the game next poses it.
    pub(crate) fn place_camera(
        &mut self,
        camera: ObjectId,
        eye: [u16; 3],
        forward: [f32; 3],
    ) -> Result<(), ObjectError> {
        let basis = &mut self.rotating_visual_mut(camera)?.basis;
        let turns = basis.words[0];
        orient_from_forward(basis, forward, [0.0, 1.0, 0.0], false);
        basis.words[0] = turns;
        self.owned_mut(camera)?.state.base.position_words = Some(eye);
        Ok(())
    }
}
