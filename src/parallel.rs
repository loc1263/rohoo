// parallel_map: corre una función async sobre muchos elementos con concurrencia acotada, conservando el orden.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::future::Future;

use futures_util::stream::{self, StreamExt};

/// Corre `f` sobre cada elemento de `items` con hasta `workers` en vuelo a la
/// vez y devuelve los resultados en el mismo orden que `items` (el resultado
/// `i` es el del elemento `i`). Sirve para bajar muchos símbolos con un mismo
/// [`Client`](crate::Client), que es seguro entre tareas; el ritmo de las
/// requests lo fija `ClientBuilder::limiter`, no `workers`.
///
/// `workers` 0 se toma como 1. Cancelar el futuro devuelto cancela los
/// elementos en curso y no inicia los pendientes.
pub async fn parallel_map<T, R, E, F, Fut>(items: Vec<T>, workers: usize, f: F) -> Vec<Result<R, E>>
where
    F: Fn(T) -> Fut,
    Fut: Future<Output = Result<R, E>>,
{
    stream::iter(items)
        .map(f)
        .buffered(workers.max(1))
        .collect()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[tokio::test(start_paused = true)]
    async fn keeps_input_order_even_when_later_items_finish_first() {
        let out = parallel_map(vec![30u64, 10, 20], 3, |ms| async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            Ok::<_, String>(ms)
        })
        .await;
        assert_eq!(out, vec![Ok(30), Ok(10), Ok(20)]);
    }

    #[tokio::test(start_paused = true)]
    async fn never_exceeds_the_worker_limit() {
        let (running, peak) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let out = parallel_map((0..10).collect(), 3, |i| {
            let (running, peak) = (&running, &peak);
            async move {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(10)).await;
                running.fetch_sub(1, Ordering::SeqCst);
                Ok::<_, String>(i)
            }
        })
        .await;
        assert_eq!(out.len(), 10);
        assert_eq!(peak.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn errors_stay_in_their_slot_and_zero_workers_means_one() {
        let out = parallel_map(vec![1, 2, 3], 0, |i| async move {
            if i == 2 {
                Err(format!("falla {i}"))
            } else {
                Ok(i)
            }
        })
        .await;
        assert_eq!(out, vec![Ok(1), Err("falla 2".to_string()), Ok(3)]);
        assert!(
            parallel_map(Vec::<i32>::new(), 4, |i| async move { Ok::<_, ()>(i) })
                .await
                .is_empty()
        );
    }
}
