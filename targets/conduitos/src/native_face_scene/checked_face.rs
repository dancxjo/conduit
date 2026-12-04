//! Private immutable content provenance, never a replacement Show authority.
use super::{Face, FaceSceneError, MaskShow};
use conduit_face::{CheckedFace, MaskShowError};
use core::ops::Deref;

pub(super) struct SceneFace(CheckedFace);

impl SceneFace {
    pub(super) fn validate(face: Face) -> Result<Self, FaceSceneError> {
        CheckedFace::validate_existing(face)
            .map(Self)
            .map_err(|_| FaceSceneError::InvalidFace)
    }

    pub(super) fn validate_show(&self, show: &MaskShow) -> Result<(), MaskShowError> {
        self.0.validate_show(show)
    }
}

// The wrapper is private and offers neither DerefMut nor mutable Face access.
// Existing borrowed layout readers retain their paths without a second Face.
impl Deref for SceneFace {
    type Target = Face;
    fn deref(&self) -> &Face {
        self.0.as_face()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        FaceSceneInput, NativeFaceScene,
        tests::{face, fixture},
    };
    use super::*;

    #[test]
    fn invalid_content_cannot_enter_any_scene_with_checked_provenance() {
        let mut invalid = face(7);
        invalid.text[0].text.push('x');
        assert!(matches!(
            NativeFaceScene::prepare(invalid, 640, 480),
            Err(FaceSceneError::InvalidFace)
        ));
    }

    #[test]
    fn checked_content_does_not_relax_stale_tampered_or_consumed_show_refusals() {
        let original = face(7);
        let show = fixture::show(&original);
        let mut scene = NativeFaceScene::prepare(original.clone(), 640, 480).unwrap();
        let current = scene.frame().unwrap().scene;
        let mut wrong = show.clone();
        wrong.show_id = serde_json::from_str("\"show/tampered\"").unwrap();
        assert_eq!(scene.check_show(&wrong), Err(FaceSceneError::StaleFace));
        let stale = fixture::show(&face(8));
        assert_eq!(scene.check_show(&stale), Err(FaceSceneError::StaleFace));
        let closed = show
            .transition(
                conduit_face::ManifestationLifecycle::Closed,
                "sign/closed".into(),
            )
            .unwrap();
        assert_eq!(scene.check_show(&closed), Err(FaceSceneError::StaleFace));
        assert_eq!(scene.frame().unwrap().scene, current);
        assert_eq!(scene.face(), &original);
        scene.input.submitted = true;
        assert_eq!(scene.check_show(&show), Err(FaceSceneError::StaleFace));
        assert!(
            scene
                .pointer_sample(100, 100, true, true, &show, 1)
                .is_err()
        );
        assert!(!matches!(
            scene.pointer_sample(100, 100, false, false, &show, 2),
            Ok(FaceSceneInput::Submitted { .. })
        ));
    }
}
