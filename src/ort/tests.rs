use super::discovery::LandmarkerChoice;

#[test]
fn landmarker_choice_holds_the_verified_files() {
    let detect = std::path::PathBuf::from("first.onnx");
    let mesh = std::path::PathBuf::from("second.onnx");
    let choice = LandmarkerChoice {
        id: "id".into(),
        files: super::discovery::LandmarkerFiles {
            detect_path: detect.clone(),
            mesh_path: mesh.clone(),
            detect_size: (128, 128),
            mesh_size: (256, 256),
        },
    };
    assert_eq!(choice.id, "id");
    assert_eq!(choice.files.detect_path, detect);
    assert_eq!(choice.files.mesh_path, mesh);
}
