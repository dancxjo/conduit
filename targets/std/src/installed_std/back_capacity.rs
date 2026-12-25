//! Pre-Play allocation-capacity accounting for installed operations.

use super::back::InstalledBack;

impl InstalledBack {
    pub(super) fn allocation_capacity(&self) -> usize {
        match self {
            Self::JsonSnapshot(back) => back.prepared_heap_bytes(),
            #[cfg(target_os = "linux")]
            Self::RecordingSnapshot(back) => back
                .retained_backing_bytes()
                .and_then(|n| n.checked_add(core::mem::size_of_val(back.as_ref())))
                .unwrap_or(usize::MAX),
            Self::MeasurementPlot(back) => back.retained_backing_bytes(),
            Self::AmbientHome(back)
            | Self::FaceContribution(back)
            | Self::ReportedGenerationFace(back) => {
                back.retained_backing_bytes().unwrap_or(usize::MAX)
            }
            Self::StartupChime(back) => back.retained_backing_bytes(),
            Self::StartupSource(_) => {
                super::startup_source_back::StartupGate::backing_bytes().unwrap_or(usize::MAX)
            }
            Self::TemporalEvidence(back) => back.allocation_capacity(),
            Self::NativeU64Expression(back) => back.retained_capacity_bytes(),
            Self::LocalExpression(back) => back.output_capacity(),
            Self::Numerical(back) => back.retained_capacity_bytes(),
            Self::QuantityCoordinate(back) => back.retained_capacity_bytes(),
            Self::MathematicalEnclosure(back) => back.retained_capacity_bytes(),
            Self::EnclosureComparison(back) => back.retained_capacity_bytes(),
            Self::NearQuantity(back) => back.retained_capacity_bytes(),
            Self::IeeeBinary64(back) => back.retained_capacity_bytes(),
            Self::TextApplyEdit(back) => back.allocation_capacity(),
            Self::DistanceFrequency(_) => 0,
            Self::KeyboardInput(_) => 0,
            Self::ButtonInput(operation) => operation.allocation_capacity(),
            Self::Tick(operation) => operation.allocation_capacity(),
            Self::PulseObserve(operation) => operation.allocation_capacity(),
            Self::TimeDebounce(operation) => operation.allocation_capacity(),
            Self::TimeTimeout(operation) => operation.allocation_capacity(),
            Self::TimeDelay(operation) => operation.allocation_capacity(),
            Self::TimeThrottle(operation) => operation.allocation_capacity(),
            Self::TimeDeadline(operation) => operation.allocation_capacity(),
            Self::TimeSample(operation) => operation.allocation_capacity(),
            Self::TimeWindow(operation) => operation.allocation_capacity(),
            Self::FlowCollect(operation) => operation.allocation_capacity(),
            Self::Pcm16Block(operation) => core::mem::size_of_val(operation.as_ref()),
            Self::FlowTraverse(operation) => operation.allocation_capacity(),
            Self::FlowSingleton(operation) => {
                operation.retained_backing_bytes().unwrap_or(usize::MAX)
            }
            Self::BodyScan(operation) => operation.allocation_capacity(),
            Self::BodyEach(operation) => operation.allocation_capacity(),
            Self::TimedButtonAttempt(operation) => operation.allocation_capacity(),
            Self::StateCount(operation) => operation.allocation_capacity(),
            Self::RoboticsSource(operation) => operation.allocation_capacity(),
            Self::MusicSynth(_) => 0,
            Self::SpeechSynthesis(_) => 0,
            Self::NativeSpeech(_) => {
                core::mem::size_of::<conduit_speech::kernel::NativeSpeechBack>()
            }
            Self::AudioRenderDemand(operation) => operation.allocation_capacity(),
            Self::AudioPlay(_) => 0,
            Self::AudioTone(_) => 0,
            Self::PcmProfileConversion(_) => 0,
            #[cfg(test)]
            Self::TestTextSource(operation) => operation.values.capacity(),
            #[cfg(test)]
            Self::TestStructuredSource(operation) => {
                operation.values.capacity() + operation.waits.capacity()
            }
            Self::TestPcmSource(_) => 0,
            Self::MicrophoneClip(_) | Self::FiniteMicrophone(_) => 0,
            Self::PcmClipFrames(operation) => operation.allocation_capacity(),
            #[cfg(any(test, feature = "local-model-proof"))]
            Self::TestSpeechSink(_) => 0,
            #[cfg(test)]
            Self::TestKeyEventSource(operation) => {
                operation.values.capacity() + operation.waits.capacity()
            }
            #[cfg(test)]
            Self::TestScalarSource(operation) => {
                operation.values.capacity() + operation.waits.capacity()
            }
            #[cfg(test)]
            Self::TestGateScript(operation) => {
                operation.items.capacity() + operation.waits.capacity()
            }
            #[cfg(test)]
            Self::TestSlowScalarSink(operation) => operation.waits.capacity(),
            #[cfg(test)]
            Self::TestTimingSource(operation) => {
                operation.values.capacity() + operation.waits.capacity()
            }
            _ => 0,
        }
    }
}
