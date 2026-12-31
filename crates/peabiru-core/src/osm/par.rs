//! Work over threads whose results are taken one at a time, in order.

use std::sync::atomic::{AtomicUsize, Ordering};

/// Items per thread worked on before their results are taken: enough that
/// the threads seldom wait for the last of them.
const AHEAD: usize = 16;

/// `take(work(item))` for each of `items`, in order: the work over up to
/// `n_threads` threads, a few items at a time, so that no more than the
/// results of these are held.
pub(crate) fn in_order<I: Sync, T: Send>(
    items: &[I],
    n_threads: usize,
    work: impl Fn(&I) -> T + Sync,
    mut take: impl FnMut(T),
) {
    let done: Result<(), std::convert::Infallible> = try_in_order(
        items,
        n_threads,
        |item| Ok(work(item)),
        |result| {
            take(result);
            Ok(())
        },
    );
    match done {
        Ok(()) => (),
        Err(never) => match never {},
    }
}

/// [`in_order`] until the first error, which is that of the first of
/// `items` that has one whatever the number of threads.
pub(crate) fn try_in_order<I: Sync, T: Send, E: Send>(
    items: &[I],
    n_threads: usize,
    work: impl Fn(&I) -> Result<T, E> + Sync,
    mut take: impl FnMut(T) -> Result<(), E>,
) -> Result<(), E> {
    let n_threads = n_threads.clamp(1, items.len().max(1));
    if n_threads == 1 {
        return items.iter().try_for_each(|item| take(work(item)?));
    }
    for some in items.chunks(AHEAD * n_threads) {
        let next = AtomicUsize::new(0);
        let mut done: Vec<(usize, Result<T, E>)> = crate::sys::scoped(0..n_threads, |_| {
            let mut out = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = some.get(i) else { break };
                out.push((i, work(item)));
            }
            out
        })
        .into_iter()
        .flatten()
        .collect();
        done.sort_unstable_by_key(|(i, _)| *i);
        done.into_iter().try_for_each(|(_, result)| take(result?))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_taken_in_order_up_to_the_first_error() {
        let items: Vec<usize> = (0..1000).collect();
        for n_threads in [1, 3, 8] {
            let mut taken = Vec::new();
            in_order(&items, n_threads, |&i| 2 * i, |x| taken.push(x));
            assert!(taken.iter().copied().eq((0..1000).map(|i| 2 * i)));

            let mut taken = 0;
            let failed = try_in_order(
                &items,
                n_threads,
                |&i| if i % 400 == 399 { Err(i) } else { Ok(i) },
                |_| {
                    taken += 1;
                    Ok(())
                },
            );
            assert_eq!((failed, taken), (Err(399), 399));
            assert_eq!(
                try_in_order(&items[..0], n_threads, |_| Err(()), |()| Ok(())),
                Ok(())
            );
        }
    }
}
