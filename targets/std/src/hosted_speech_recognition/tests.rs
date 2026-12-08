use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;

pub(super) fn fixture(script: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "conduit-whisper-adapter-test-{}-{}",
        std::process::id(),
        NEXT_WORKSPACE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    let executable = root.join("whisper-cli");
    let model = root.join("model.bin");
    fs::write(&executable, script).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(&model, b"bounded model").unwrap();
    (root, executable, model)
}

pub(super) fn discover(executable: &Path, model: &Path) -> WhisperDiscovery {
    let discovery = WhisperDiscovery::inspect(executable, model).unwrap();
    let coverage = crate::hosted_language::tests::fixture_coverage(
        &discovery.provider_identity(),
        "en",
        "language/english",
    );
    discovery.declare_language_coverage(coverage).unwrap()
}
fn english() -> conduit_language::LanguageRequest {
    crate::hosted_language::tests::request("language/english")
}

pub(super) fn pcm(samples: &[i16]) -> Vec<u8> {
    let payload = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect::<Vec<_>>();
    PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        16_000,
        PcmChannelLayout::Mono,
        samples.len() as u16,
        1,
        0,
        false,
    )
    .unwrap()
    .encode_frame(&payload)
    .unwrap()
}

fn limits(timeout: Duration) -> WhisperLimits {
    WhisperLimits {
        maximum_audio_bytes: conduit_tongues::MAXIMUM_RECOGNITION_AUDIO_BYTES as u32,
        maximum_text_bytes: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u16,
        threads: 2,
        timeout,
    }
}

#[test]
fn exact_provider_emits_canonical_recognition_and_receipt() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
out=
language=
while [ $# -gt 0 ]; do
  case "$1" in
    --output-file) out=$2; shift 2;;
    --language) language=$2; shift 2;;
    *) shift;;
  esac
done
[ "$language" = en ] || exit 17
printf 'Rosehip House, status\n' > "${out}.txt"
"#,
    );
    let discovery = discover(&executable, &model);
    let expected_model = discovery.model_sha256.clone();
    let mut adapter = discovery
        .initialize(limits(Duration::from_secs(2)))
        .unwrap();
    let evidence = adapter.enable_evidence_text();
    let audio = pcm(&[1, -2, 3, -4]);
    let encoded = adapter.recognize(&audio, &english(), || false).unwrap();
    let result = conduit_tongues::decode_speech_recognition_result(&encoded).unwrap();
    let conduit_tongues::SpeechRecognitionResult::Recognized(result) = result else {
        panic!("fixture provider did not produce recognized semantic info")
    };
    assert_eq!(result.text().get(), "Rosehip House, status");
    assert_eq!(evidence.bytes().unwrap(), b"Rosehip House, status");
    let receipt = adapter.take_receipt().unwrap();
    assert_eq!(receipt.audio_sha256, Sha256::digest(&audio).as_slice());
    assert_eq!(adapter.discovery().model_sha256, expected_model);
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn timeout_kills_provider_and_missing_output_is_failure() {
    let (root, executable, model) = fixture("#!/bin/sh\nsleep 2\n");
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_millis(20)))
        .unwrap();
    assert_eq!(
        adapter.recognize(&pcm(&[1]), &english(), || false),
        Err(WhisperFailure::Timeout)
    );
    drop(adapter);
    fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(1)))
        .unwrap();
    assert_eq!(
        adapter.recognize(&pcm(&[1]), &english(), || false),
        Err(WhisperFailure::ReadFailed)
    );
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn profile_bounds_and_cancellation_fail_distinctly() {
    let (root, executable, model) = fixture("#!/bin/sh\nsleep 2\n");
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(1)))
        .unwrap();
    assert_eq!(
        adapter.recognize(&pcm(&[1]), &english(), || true),
        Err(WhisperFailure::Cancelled)
    );
    let stereo = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        16_000,
        PcmChannelLayout::StereoLeftRight,
        1,
        1,
        0,
        false,
    )
    .unwrap()
    .encode_frame(&[0, 0, 0, 0])
    .unwrap();
    assert_eq!(
        adapter.recognize(&stereo, &english(), || false),
        Err(WhisperFailure::UnsupportedPcmProfile)
    );
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bare_discovery_and_wrong_language_never_start_the_provider() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
touch "$(dirname "$0")/provider-started"
exit 0
"#,
    );
    let bare = WhisperDiscovery::inspect(&executable, &model).unwrap();
    let mut adapter = bare.initialize(limits(Duration::from_secs(1))).unwrap();
    assert!(adapter.offer().realization_properties.is_empty());
    assert_eq!(
        adapter.recognize(&pcm(&[1]), &english(), || false),
        Err(WhisperFailure::Language(HostedLanguageRefusal::Coverage(
            conduit_language::LanguageCoverageRefusal::Undeclared
        )))
    );
    drop(adapter);
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(1)))
        .unwrap();
    let french = crate::hosted_language::tests::request("language/french");
    assert_eq!(
        adapter.recognize(&pcm(&[1]), &french, || false),
        Err(WhisperFailure::Language(HostedLanguageRefusal::Coverage(
            conduit_language::LanguageCoverageRefusal::Language
        )))
    );
    assert!(!root.join("provider-started").exists());
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn another_artifact_cannot_lend_coverage_and_source_drift_is_distinct() {
    let (root, executable, model) = fixture("#!/bin/sh\nexit 0\n");
    let discovery = WhisperDiscovery::inspect(&executable, &model).unwrap();
    let foreign = crate::hosted_language::tests::fixture_coverage(
        "whisper/provider/another-source",
        "en",
        "language/english",
    );
    assert_eq!(
        discovery.clone().declare_language_coverage(foreign),
        Err(WhisperFailure::Language(HostedLanguageRefusal::Artifact))
    );
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(1)))
        .unwrap();
    fs::write(&model, b"changed model").unwrap();
    assert_eq!(
        adapter.recognize(&pcm(&[1]), &english(), || false),
        Err(WhisperFailure::ProviderChanged)
    );
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn clip_blocks_reach_whisper_as_one_wav_and_cancel_before_spawn() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
while [ "$#" -gt 0 ]; do
  case "$1" in
    --file) wav=$2; shift ;;
    --output-file) out=$2; shift ;;
  esac
  shift
done
cp "$wav" "$0.received.wav" || exit 1
printf 'Synthetic turn\n' > "${out}.txt"
"#,
    );
    let mut adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let first = pcm(&[1, -2]);
    let second = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        16_000,
        PcmChannelLayout::Mono,
        1,
        1,
        2,
        false,
    )
    .unwrap()
    .encode_frame(&3_i16.to_le_bytes())
    .unwrap();
    let clip = conduit_audio::encode_pcm_clip(&[&first, &second]).unwrap();

    let mut checks = 0;
    let cancelled = adapter.recognize_clip(&clip, &english(), || {
        checks += 1;
        checks == 2
    });
    let received = root.join("whisper-cli.received.wav");
    assert!(matches!(cancelled, Err(WhisperFailure::Cancelled)));
    assert!(!received.exists());
    assert!(adapter.take_receipt().is_none());

    let silence = conduit_audio::encode_pcm_clip(&[&pcm(&[0, 0])]).unwrap();
    let result = adapter
        .recognize_clip(&silence, &english(), || false)
        .unwrap();
    assert!(matches!(
        conduit_tongues::decode_speech_recognition_result(&result).unwrap(),
        conduit_tongues::SpeechRecognitionResult::NoSpeech(_)
    ));
    assert!(!received.exists());
    assert_eq!(adapter.take_receipt().unwrap().text_bytes, 0);

    adapter.recognize_clip(&clip, &english(), || false).unwrap();
    let wav = fs::read(received).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 42);
    assert_eq!(&wav[36..44], b"data\x06\0\0\0");
    assert_eq!(&wav[44..], &[1, 0, 254, 255, 3, 0]);
    assert_eq!(
        adapter.take_receipt().unwrap().audio_sha256,
        <[u8; 32]>::from(Sha256::digest(&clip))
    );
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn whisper_launch_worker_retains_one_slot_and_detects_model_drift() {
    let (root, executable, model) = fixture("#!/bin/sh\nexit 1\n");
    let adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let pcm = pcm(&[0; 320]);
    let clip = conduit_audio::encode_pcm_clip(&[&pcm]).unwrap();
    let mut worker = WhisperWindowWorker::prepare(&adapter, &english(), clip.len()).unwrap();
    worker.dispatch(&clip).unwrap();
    assert_eq!(worker.dispatch(&clip), Err(WhisperFailure::ProviderLost));

    fn collect(worker: &mut WhisperWindowWorker) -> Result<PendingRecognition, WhisperFailure> {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(operation) = worker.poll()? {
                return Ok(operation);
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    assert!(collect(&mut worker).is_ok());
    fs::write(&model, b"changed model").unwrap();
    worker.dispatch(&clip).unwrap();
    assert!(matches!(
        collect(&mut worker),
        Err(WhisperFailure::ProviderChanged)
    ));
    drop(worker);
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn diagnostic_limit_accepts_exact_extent_and_retires_overflowing_provider() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
out=
while [ $# -gt 0 ]; do
  case "$1" in
    --output-file) out=$2; shift 2;;
    *) shift;;
  esac
done
if [ -e "${0%/*}/overflow" ]; then
    printf '%8193s' ' ' >&2
    exec sleep 30
fi
printf '%8192s' ' ' >&2
printf 'Pete, status\n' > "$out.txt"
"#,
    );
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(5)))
        .unwrap();
    let audio = pcm(&[1, -2, 3, -4]);
    adapter.recognize(&audio, &english(), || false).unwrap();
    assert_eq!(adapter.take_receipt().unwrap().diagnostic_bytes, 8192);
    fs::write(root.join("overflow"), []).unwrap();
    assert_eq!(
        adapter.recognize(&audio, &english(), || false),
        Err(WhisperFailure::OutputOverflow),
    );
    assert!(!adapter.workspace.join("turn").exists());
    fs::remove_file(root.join("overflow")).unwrap();
    adapter.recognize(&audio, &english(), || false).unwrap();
    assert_eq!(adapter.take_receipt().unwrap().diagnostic_bytes, 8192);
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn provider_transcript_file_is_capped_before_collection() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
out=
while [ $# -gt 0 ]; do
  case "$1" in
    --output-file) out=$2; shift 2;;
    *) shift;;
  esac
done
if [ -e "${0%/*}/overflow" ]; then
    printf '%65536s' ' ' > "$out.txt"
    exit 19
fi
printf 'Pete, status%4340s' ' ' > "$out.txt"
"#,
    );
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(5)))
        .unwrap();
    let audio = pcm(&[1, -2, 3, -4]);
    adapter.recognize(&audio, &english(), || false).unwrap();
    fs::write(root.join("overflow"), []).unwrap();
    let clip = conduit_audio::encode_pcm_clip(&[&audio]).unwrap();
    let mut pending = adapter
        .launch_configuration()
        .begin_clip(&clip, &english(), || false)
        .unwrap();
    let result = adapter.workspace.join("turn/result.txt");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if fs::metadata(&result).is_ok_and(|metadata| metadata.len() >= 4353) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "provider did not write its capped file"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(fs::metadata(&result).unwrap().len(), 4353);
    assert_eq!(
        adapter.wait_for_recognition(&mut pending, || false),
        Err(WhisperFailure::OutputOverflow),
    );
    assert!(!adapter.workspace.join("turn").exists());
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn provider_address_space_limit_reaches_child_without_changing_host() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
out=
while [ $# -gt 0 ]; do
  case "$1" in
    --output-file) out=$2; shift 2;;
    *) shift;;
  esac
done
while read -r a b c soft hard unit; do
    if [ "$a $b $c" = 'Max address space' ]; then
        [ "$soft" = 67108864 ] && [ "$hard" = 67108864 ] || exit 17
        printf 'Pete, status\n' > "$out.txt"
        exit 0
    fi
done < /proc/self/limits
exit 18
"#,
    );
    let host_before = fs::read("/proc/self/limits").unwrap();
    let budget = core::num::NonZeroU64::new(64 * 1024 * 1024).unwrap();
    let mut adapter = discover(&executable, &model)
        .initialize_with_address_space_limit(limits(Duration::from_secs(5)), budget)
        .unwrap();
    let audio = pcm(&[1, -2, 3, -4]);
    adapter.recognize(&audio, &english(), || false).unwrap();
    assert_eq!(fs::read("/proc/self/limits").unwrap(), host_before);
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn committed_window_compares_and_encodes_borrowed_fields_without_heap_growth() {
    let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[1, -2, 3, -4])]).unwrap();
    let input_digest = Sha256::digest(&clip).into();
    let result = conduit_tongues::recognized_result(
        input_digest,
        clip.len() as u32,
        "fixture/provider@1".into(),
        "Pete, status".into(),
    )
    .unwrap();
    let mut output =
        Vec::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES as usize);
    let probe = crate::allocation_probe::begin();
    let encoded = conduit_tongues::encode_recognized_clip_result_into(&clip, result, &mut output);
    assert_eq!(probe.finish_bytes(), 0);
    assert_eq!(encoded, Ok(true));
    use conduit_plot::rust_binding::NativeRustBinding;
    let turn = conduit_tongues::CommittedClipTurn::decode(&output).unwrap();
    assert_eq!(turn.message().text, "Pete, status");
}

#[test]
fn committed_transcript_and_receipt_complete_without_owned_semantic_result() {
    let (root, executable, model) = fixture("#!/bin/sh\nexit 99\n");
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(2)))
        .unwrap();
    let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[1, -2, 3, -4])]).unwrap();
    let digest = Sha256::digest(&clip).into();
    let mut output =
        Vec::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES as usize);
    let probe = crate::allocation_probe::begin();
    let completed = adapter.complete_transcript(
        "Pete, status",
        digest,
        clip.len() as u32,
        17,
        |transcript| {
            conduit_tongues::encode_recognized_clip_transcript_into(
                &clip,
                &transcript.audio_sha256,
                transcript.audio_extent_bytes,
                transcript.provider,
                transcript.text,
                &mut output,
            )
            .map_err(|_| WhisperFailure::InvalidProvider)
        },
    );
    assert_eq!(probe.finish_bytes(), 0);
    assert_eq!(completed, Ok(true));
    let receipt = adapter.take_receipt().unwrap();
    assert_eq!(receipt.diagnostic_bytes, 17);
    assert_eq!(
        receipt.text_sha256,
        Some(format!("{:x}", Sha256::digest(b"Pete, status"))),
    );
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn coverage_check_retains_the_exact_selected_declaration_without_allocating() {
    let (root, executable, model) = fixture("#!/bin/sh\nexit 1\n");
    let adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(2)))
        .unwrap();
    let offer = adapter.clip_offer();
    let [coverage] = offer.realization_properties.as_slice() else {
        panic!("fixture must select one coverage declaration");
    };
    let expected: [u8; 32] = Sha256::digest(coverage.canonical_value()).into();
    let different = crate::hosted_language::tests::fixture_coverage(
        &adapter.provider_identity(),
        "eng",
        "language/english",
    );
    let different = conduit_language::language_coverage_property(different).unwrap();
    let different: [u8; 32] = Sha256::digest(different.canonical_value()).into();
    let valid_request = english();
    let wrong_request = crate::hosted_language::tests::request("language/french");
    let probe = crate::allocation_probe::begin();
    let exact = adapter.validate_standing_language(expected, &valid_request);
    let mismatch = adapter.validate_standing_language(different, &valid_request);
    let wrong_language = adapter.validate_standing_language(expected, &wrong_request);
    assert_eq!(probe.finish_bytes(), 0);
    assert_eq!(exact, Ok(()));
    assert_eq!(
        mismatch,
        Err(WhisperFailure::Language(HostedLanguageRefusal::Artifact))
    );
    assert_eq!(
        wrong_language,
        Err(WhisperFailure::Language(HostedLanguageRefusal::Coverage(
            conduit_language::LanguageCoverageRefusal::Language,
        ))),
    );
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn exact_silent_clip_reports_no_speech_without_starting_provider() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
printf 'started' > "${0%/*}/started"
exit 1
"#,
    );
    let mut adapter = discover(&executable, &model)
        .initialize(limits(Duration::from_secs(2)))
        .unwrap();
    let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[0; 160])]).unwrap();
    let result = adapter.recognize_clip(&clip, &english(), || false).unwrap();
    assert!(matches!(
        conduit_tongues::decode_speech_recognition_result(&result).unwrap(),
        conduit_tongues::SpeechRecognitionResult::NoSpeech(_),
    ));
    assert!(matches!(
        conduit_tongues::project_recognized_text(&result),
        Err(conduit_tongues::RecognitionTextRefusal::NotRecognized)
    ));
    assert!(!root.join("started").exists());
    assert!(adapter.take_receipt().unwrap().text_sha256.is_none());
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}
