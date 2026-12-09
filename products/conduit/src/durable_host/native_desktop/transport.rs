//! One outstanding native presentation exchange on its original funded route.
use super::*;
use std::{
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    thread::{self, JoinHandle},
};

type Route = FundedNativeContext<NativeRoute>;
type DisplayModel = FundedNativeContext<Model>;

pub(super) struct ConnectScope {
    pub state: PathBuf,
    pub advertisement: conduit_core::HostAdvertisement,
}

impl ConnectScope {
    // Standalone temporary Root backing for the captured Host offer and
    // path, distinct from the retained native route and TLS residence.
    pub(super) const BACKING_BYTES: usize = 8 * 1024 * 1024;
}

pub(super) enum Work {
    Connect(FundedNativeContext<ConnectScope>, FundedNativeContext<()>),
    Refresh(Route),
    Acknowledge(Route, DisplayModel),
}

pub(super) enum Completion {
    Connected(Result<Route, String>),
    Refreshed(Result<(), String>, Route),
    Acknowledged(Result<bool, String>, Route, DisplayModel),
}

pub(super) struct Worker {
    commands: Option<SyncSender<Work>>,
    completions: Receiver<Completion>,
    thread: Option<JoinHandle<()>>,
    pending: bool,
}

impl Worker {
    const STACK_BYTES: usize = 2 * 1024 * 1024;

    pub(super) fn backing_bytes() -> usize {
        // A single command can move between the foreground, both one-slot
        // channels and the worker. Charge their fixed metadata independently
        // of the existing IMAGE-funded route and model.
        Self::STACK_BYTES + 16 * 1024
    }

    pub(super) fn new() -> Result<Self, String> {
        let (commands, receive) = mpsc::sync_channel(1);
        let (complete, completions) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("conduit-native-show".into())
            .stack_size(Self::STACK_BYTES)
            .spawn(move || {
                while let Ok(work) = receive.recv() {
                    let outcome = match work {
                        Work::Connect(scope, reservation) => {
                            // SAFETY: the foreground reserved the established
                            // managed route extent before opening transport.
                            let result = unsafe {
                                reservation.try_replace(|()| {
                                    let scope = scope.get();
                                    NativeRoute::connect_current(&scope.state, &scope.advertisement)
                                })
                            };
                            Completion::Connected(result)
                        }
                        Work::Refresh(mut route) => {
                            Completion::Refreshed(route.with_mut(NativeRoute::refresh), route)
                        }
                        Work::Acknowledge(mut route, model) => {
                            let result = match model.get().shown.as_ref() {
                                Some(shown) => route.with_mut(|route| route.acknowledge(shown)),
                                None => Err("native Mask did not acknowledge scanout".into()),
                            };
                            Completion::Acknowledged(result, route, model)
                        }
                    };
                    if complete.send(outcome).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| format!("prepare native presentation transport: {error}"))?;
        Ok(Self {
            commands: Some(commands),
            completions,
            thread: Some(thread),
            pending: false,
        })
    }

    pub(super) fn pending(&self) -> bool {
        self.pending
    }

    pub(super) fn submit(&mut self, work: Work) -> Option<Work> {
        let Some(commands) = self.commands.as_ref().filter(|_| !self.pending) else {
            return Some(work);
        };
        match commands.try_send(work) {
            Ok(()) => {
                self.pending = true;
                None
            }
            Err(TrySendError::Full(work) | TrySendError::Disconnected(work)) => Some(work),
        }
    }

    pub(super) fn poll(&mut self) -> Result<Option<Completion>, String> {
        match self.completions.try_recv() {
            Ok(outcome) => {
                self.pending = false;
                Ok(Some(outcome))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("native presentation transport ended".into()),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // At most one outstanding result fits its slot, so observing shutdown
        // cannot deadlock the worker's last completion send.
        self.commands.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
