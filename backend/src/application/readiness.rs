use super::ports::{Readiness, ReadinessProbe};

/// Answers whether the service is ready to serve requests.
#[derive(Debug, Clone)]
pub struct CheckReadiness<P> {
    probe: P,
}

impl<P: ReadinessProbe> CheckReadiness<P> {
    pub fn new(probe: P) -> Self {
        Self { probe }
    }

    pub fn execute(&self) -> Readiness {
        self.probe.probe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Unready;

    impl ReadinessProbe for Unready {
        fn probe(&self) -> Readiness {
            Readiness::NotReady {
                reason: "storage is unreachable".to_string(),
            }
        }
    }

    #[test]
    fn reports_the_probe_result() {
        assert_eq!(
            CheckReadiness::new(Unready).execute(),
            Readiness::NotReady {
                reason: "storage is unreachable".to_string()
            }
        );
    }
}
