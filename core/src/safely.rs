//! A net below what mustn't stop: one mistake of ours in a call or in a
//! message shouldn't cost more than that moment or that message.

use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
    time::Duration,
};

use futures_util::FutureExt;

use crate::error::{Error, Result};

/// So that something that fails each time keeps no processor busy.
const ANEW_AFTER: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 5 });

/// What a panic says.
pub fn why(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    text.or(panic.downcast_ref::<&str>().copied()).unwrap_or("it doesn't say why")
}

/// What `work` comes to: an error as well if it panics.
pub(crate) fn safely<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| Err(Error::Invalid(why(&*panic).to_owned())))
}

/// Does something that goes on for as long as it's needed, and begins anew
/// when it panics. `work` starts it, and hears whether that's again.
pub async fn go_on<F: Future<Output = ()>>(name: &str, mut work: impl FnMut(bool) -> F) {
    let mut again = false;
    while let Err(panic) = AssertUnwindSafe(async { work(again).await }).catch_unwind().await {
        tracing::error!("{name} failed, and begins anew: {}", why(&*panic));
        tokio::time::sleep(ANEW_AFTER).await;
        again = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_an_error_that_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let mut connection = crate::store::open(&dir.path().join("tether.db"), &[1; 32]).unwrap();
        connection.execute("CREATE TABLE done (what TEXT)", []).unwrap();
        let mut done = |what: &str| {
            safely(|| {
                let transaction = connection.transaction()?;
                transaction.execute("INSERT INTO done VALUES (?1)", [what])?;
                assert_ne!(what, "wrong", "that's {what}");
                transaction.commit()?;
                Ok(())
            })
        };
        assert!(done("one").is_ok());
        assert!(done("wrong").unwrap_err().to_string().contains("that's wrong"));
        assert!(done("two").is_ok());
        let all: String = connection.query_row("SELECT group_concat(what) FROM done", [], |row| row.get(0)).unwrap();
        assert_eq!(all, "one,two");
    }

    #[tokio::test]
    async fn what_mustnt_stop_begins_anew() {
        let mut starts = Vec::new();
        go_on("the test", |again| {
            starts.push(again);
            let start = starts.len();
            assert_ne!(start, 2);
            async move {
                tokio::task::yield_now().await;
                assert_eq!(start, 4);
            }
        })
        .await;
        assert_eq!(starts, [false, true, true, true]);
    }
}
