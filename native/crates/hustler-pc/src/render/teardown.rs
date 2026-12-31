// VODKA Continued, 2026-12-29. Guard Wine exit across graphics provider startup, use and destruction.
use std::sync::Mutex;

use super::submit::lock;

pub(super) static STREAMLINE: Providers = Providers::new();
pub(super) static GENERATORS: Providers = Providers::new();

// No SDK or logging call runs under this lock. A new context either
// registers before close sees the count or never enters the SDK.
pub(super) struct Providers(Mutex<State>);

struct State {
    closing: bool,
    active: usize,
    resident: bool,
}

pub(super) struct Lifetime<'a> {
    providers: &'a Providers,
}

impl Providers {
    const fn new() -> Self {
        Self(Mutex::new(State { closing: false, active: 0, resident: false }))
    }

    pub(super) fn begin(&self) -> Result<Lifetime<'_>, String> {
        let mut state = lock(&self.0);
        if state.closing {
            return Err("the game is closing".into());
        }
        state.active += 1;
        Ok(Lifetime { providers: self })
    }

    // An initialized session with no shutdown call, or a failed destroy.
    pub(super) fn keep(&self) {
        lock(&self.0).resident = true;
    }

    fn close(&self) -> bool {
        let mut state = lock(&self.0);
        state.closing = true;
        state.resident || state.active != 0
    }
}

impl Drop for Lifetime<'_> {
    fn drop(&mut self) {
        lock(&self.providers.0).active -= 1;
    }
}

pub(crate) fn close() -> (bool, bool) {
    (STREAMLINE.close(), GENERATORS.close())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_is_live_even_if_binding_fails_after_init() {
        for initialized in [false, true] {
            let stream = Providers::new();
            let start = || -> Result<(), String> {
                let _creating = stream.begin()?;
                if !initialized {
                    return Err("init failed".into());
                }
                stream.keep();
                Err("device refused".into())
            };
            assert!(start().is_err());
            assert_eq!(stream.close(), initialized);
        }
    }

    #[test]
    fn an_earlier_flight_and_a_failed_create_do_not_hide_a_live_context() {
        let providers = Providers::new();
        let flight = providers.begin().unwrap();
        let next = providers.begin().unwrap();
        drop(flight);
        let refused = || -> Result<(), String> {
            let _creating = providers.begin()?;
            Err("refused".into())
        };
        assert!(refused().is_err());
        assert!(providers.close());
        assert!(providers.begin().is_err());
        drop(next);
        assert!(!providers.close());
        assert!(providers.begin().is_err());
    }

    #[test]
    fn closing_during_creation_or_destruction_sees_the_provider() {
        for starting in [false, true] {
            let providers = Providers::new();
            let (tx, rx) = std::sync::mpsc::channel();
            let (resume, wait) = std::sync::mpsc::channel();
            std::thread::scope(|scope| {
                let providers = &providers;
                scope.spawn(move || {
                    let _lifetime = providers.begin().unwrap();
                    let blocked = || {
                        tx.send(()).unwrap();
                        wait.recv().unwrap();
                    };
                    if starting {
                        blocked();
                    } else {
                        struct Sdk<F: Fn()>(F);
                        impl<F: Fn()> Drop for Sdk<F> {
                            fn drop(&mut self) {
                                (self.0)();
                            }
                        }
                        let _destroy = Sdk(blocked);
                    }
                });
                rx.recv().unwrap();
                assert!(providers.close());
                assert!(providers.begin().is_err());
                resume.send(()).unwrap();
            });
            assert!(!providers.close());
        }
    }

    #[test]
    fn no_new_provider_while_hiding_the_window() {
        let providers = Providers::new();
        assert!(!providers.close());
        assert!(providers.begin().is_err());
        let failed = Providers::new();
        let creating = failed.begin().unwrap();
        failed.keep();
        drop(creating);
        assert!(failed.close());
    }
}
