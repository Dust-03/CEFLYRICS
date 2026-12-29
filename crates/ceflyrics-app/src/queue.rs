//! Los pedidos de la consola que no esperan respuesta: salen de a uno y en orden, y al cerrar se terminan.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use serde_json::Value;

#[derive(Default)]
struct Count {
    asked: u64,
    done: u64,
}

pub struct Queue {
    jobs: Mutex<Sender<(String, Vec<Value>)>>,
    count: Arc<(Mutex<Count>, Condvar)>,
}

impl Queue {
    pub fn start(run: impl Fn(&str, &[Value]) + Send + 'static) -> Self {
        let (jobs, pending) = channel::<(String, Vec<Value>)>();
        let count = Arc::<(Mutex<Count>, Condvar)>::default();
        let finished = count.clone();
        std::thread::spawn(move || {
            for (method, args) in pending {
                // Si uno falla de golpe, los que siguen se guardan igual.
                let _ = catch_unwind(AssertUnwindSafe(|| run(&method, &args)));
                finished.0.lock().unwrap().done += 1;
                finished.1.notify_all();
            }
        });
        Self { jobs: Mutex::new(jobs), count }
    }

    pub fn push(&self, method: String, args: Vec<Value>) {
        self.count.0.lock().unwrap().asked += 1;
        let _ = self.jobs.lock().unwrap().send((method, args));
    }

    /// Espera lo pedido hasta ahora: una lectura tiene que ver lo que se guardó antes.
    /// Con tope, porque un pedido puede necesitar la ventana justo cuando se está cerrando.
    pub fn settle(&self, limit: Duration) {
        let count = self.count.0.lock().unwrap();
        let asked = count.asked;
        drop(self.count.1.wait_timeout_while(count, limit, |count| count.done < asked));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_order_survives_a_panic_and_waits_for_what_was_asked() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let queue = Queue::start(move |method, _| {
            std::thread::sleep(Duration::from_millis(5));
            assert_ne!(method, "falla");
            log.lock().unwrap().push(method.to_string());
        });
        for method in ["1", "falla", "2", "3"] {
            queue.push(method.into(), Vec::new());
        }
        queue.settle(Duration::from_secs(5));
        assert_eq!(*seen.lock().unwrap(), ["1", "2", "3"]);
    }
}
