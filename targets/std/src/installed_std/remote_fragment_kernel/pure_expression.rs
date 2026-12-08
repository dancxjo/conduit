//! Bounded pure expression completion for admitted fragments.
use super::super::pure_expression_back;
use super::*;

impl InstalledRemoteFragment {
    pub(super) fn complete_pure_expression_host_call(
        &mut self,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        filter: bool,
    ) -> Result<bool, String> {
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote pure expression input: {error:?}"))?;
        let evaluator = self
            .pure_expression_hosts
            .get_mut(usize::from(request.node.0))
            .and_then(Option::as_mut)
            .ok_or("remote pure expression request has no admitted evaluator")?;
        let result = if filter {
            evaluator.execute_filter(input)
        } else {
            evaluator.execute(input).map(Some)
        };
        let (output, failure) = match result {
            Ok(bytes) => {
                let output = bytes
                    .map(|bytes| self.scheduler.store_host_value(bytes))
                    .transpose()
                    .map_err(|error| format!("store remote pure expression output: {error:?}"))?
                    .map(|value| BoundedValueRef::new(value, maximum_output_bytes))
                    .transpose()
                    .map_err(|error| format!("bound remote pure expression output: {error:?}"))?;
                (output, None)
            }
            Err(refusal) => (
                None,
                Some(conduit_kernel::Failure {
                    code: conduit_kernel::FailureCode::HostCallFailed,
                    detail: pure_expression_back::refusal_detail(&refusal),
                }),
            ),
        };
        self.complete_host_call(
            request,
            HostCallOutcome {
                disposition: if failure.is_some() {
                    HostCallDisposition::Failed
                } else {
                    HostCallDisposition::Completed
                },
                output,
                failure,
            },
        )?;
        Ok(true)
    }
}
