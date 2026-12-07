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

    pub async fn execute(&self) -> Readiness {
        self.probe.probe().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::future::Future;

    struct Unready;

    impl ReadinessProbe for Unready {
        fn probe(&self) -> impl Future<Output = Readiness> + Send + 'static {
            std::future::ready(Readiness::NotReady {
                reason: "storage is unreachable".to_string(),
            })
        }
    }

    #[tokio::test]
    async fn reports_the_probe_result() {
        assert_eq!(
            CheckReadiness::new(Unready).execute().await,
            Readiness::NotReady {
                reason: "storage is unreachable".to_string()
            }
        );
    }
}
