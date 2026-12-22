use conduit_face::{Face, GraphicsCommandKind};
use conduitos::native_face_scene::NativeFaceScene;

pub(super) fn headings(face: Face) -> Vec<String> {
    let scene = NativeFaceScene::prepare(face, 1280, 800).unwrap();
    let mut text = Vec::new();
    for page in 0..scene.pages() {
        let frame = scene.frame_at_page(page).unwrap();
        for command in frame.scene.commands() {
            if command.kind == GraphicsCommandKind::Text {
                text.push(command.payload().to_owned());
            }
        }
    }
    text
}
