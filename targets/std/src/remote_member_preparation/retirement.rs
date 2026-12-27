impl crate::StdHost {
    /// Local kernel and attachment custody only. The service still owns
    /// protocol sessions, provider workers and any pending transitions.
    pub fn member_resources_idle(&self) -> bool {
        self.kernel_resources.is_idle()
            && self.terminal_attachment.is_none()
            && self.mcp_attachment.is_none()
            && self.body_conversation_context.is_none()
    }
}

#[cfg(test)]
#[test]
fn member_stop_requires_released_kernel_and_provider_custody() {
    let (mut host, plan, _) = crate::host_execution::scalar_tape_fixture::prepare(
        "plot arithmetic (\n >> value: U64\n result: U64 >>\n) = (. + 1)\n",
        "arithmetic",
        true,
    );
    assert!(host.member_resources_idle());
    let actual = host.advertisement().clone();
    let reservation = host
        .kernel_resources
        .prepare_and_reserve(&actual, &plan.fragments[0])
        .unwrap();
    assert!(!host.member_resources_idle());
    host.kernel_resources.release(reservation).unwrap();
    assert!(host.member_resources_idle());
    let (attached, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
    host.terminal_attachment = Some(attached);
    assert!(!host.member_resources_idle());
    host.terminal_attachment = None;
    host.kernel_resources.quarantine_retirement(Vec::new());
    assert!(!host.member_resources_idle());
}
