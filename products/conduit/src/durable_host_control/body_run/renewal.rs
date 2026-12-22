//! Advance a service-owned worker and renew only after a confirmed deadline release.
use super::*;

pub(in crate::durable_host_control) struct BodyRenewal {
    pub(super) maximum_millis: u64,
    pub(super) remaining: u16,
    pub(super) selected: Option<StartupSelection>,
}

impl DurableHostRuntime {
    pub(in crate::durable_host_control) fn progress_owned_body(&mut self) -> Result<(), String> {
        let HostSource::Body {
            owner,
            root,
            running,
        } = &mut self.host
        else {
            return Ok(());
        };
        let Some(worker) = running else {
            return Ok(());
        };
        if worker.progress(owner, root)? {
            let deadline = match worker {
                OwnedRunWorker::General(worker) => worker.retained_clean_deadline(),
                OwnedRunWorker::Cohort(worker) => worker.retained_clean_deadline(owner),
                _ => false,
            };
            *running = None;
            if let Some(mut renewal) = self.body_renewal.take().filter(|_| deadline) {
                let result = (|| {
                    if let Some(selection) = &mut renewal.selected {
                        selection.select_renewal_routes()?;
                    }
                    self.start_owned_body_selected(
                        renewal.maximum_millis,
                        None,
                        renewal.selected,
                        renewal.remaining - 1,
                        false,
                        false,
                    )
                })();
                if let Err(error) = result {
                    eprintln!("Body Play renewal refused: {error}");
                }
            }
        }
        Ok(())
    }
}
