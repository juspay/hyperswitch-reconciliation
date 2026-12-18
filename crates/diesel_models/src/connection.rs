use std::future::Future;

use async_bb8_diesel::AsyncConnection;
use async_trait::async_trait;
use diesel::{result::Error as DieselError, PgConnection};

use std::sync::Arc;

use crate::{
    query::entry::{write_pending_balances, PendingBalances},
    PgPooledConn,
};

/// A connection checked out of the pool. It goes back to the pool when dropped.
pub type PooledConn<'a> =
    bb8::PooledConnection<'a, async_bb8_diesel::ConnectionManager<PgConnection>>;

/// A connection that read queries can run on.
pub trait ReadConnection: Send + Sync {
    fn inner(&self) -> &PgPooledConn;
}

/// A connection that write queries can run on. Every write connection can also read.
#[async_trait]
pub trait WriteConnection: ReadConnection {
    /// Runs `f` in a database transaction, giving it the transaction's write connection.
    /// Commits if `f` returns `Ok`, rolls back if it returns `Err`.
    async fn transaction<R, E, F, Fut>(&self, f: F) -> Result<R, E>
    where
        R: Send + 'static,
        E: From<DieselError> + Send + 'static,
        F: FnOnce(WriteConn<'static>) -> Fut + Send,
        Fut: Future<Output = Result<R, E>> + Send,
    {
        self.inner()
            .transaction_async(|conn| f(WriteConn::owned(conn, None)))
            .await
    }

    /// Where account balance deltas of the current database transaction are collected, if they
    /// are written at its end rather than one UPDATE at a time.
    fn pending_balances(&self) -> Option<&PendingBalances> {
        None
    }
}

/// A connection for read queries only.
pub struct ReadConn<'a>(PooledConn<'a>);

impl<'a> ReadConn<'a> {
    pub fn new(conn: PooledConn<'a>) -> Self {
        Self(conn)
    }
}

/// A connection for write queries. It can also read.
pub struct WriteConn<'a> {
    inner: WriteInner<'a>,
    pending_balances: Option<Arc<PendingBalances>>,
}

// `Pooled` holds a guard borrowed from the pool. `Owned` holds the connection `transaction`
// hands its closure by value.
enum WriteInner<'a> {
    Pooled(PooledConn<'a>),
    Owned(PgPooledConn),
}

impl<'a> WriteConn<'a> {
    pub fn new(conn: PooledConn<'a>) -> Self {
        Self { inner: WriteInner::Pooled(conn), pending_balances: None }
    }
}

impl WriteConn<'static> {
    fn owned(conn: PgPooledConn, pending_balances: Option<Arc<PendingBalances>>) -> Self {
        Self { inner: WriteInner::Owned(conn), pending_balances }
    }
}

impl ReadConnection for ReadConn<'_> {
    fn inner(&self) -> &PgPooledConn {
        &self.0
    }
}

impl ReadConnection for WriteConn<'_> {
    fn inner(&self) -> &PgPooledConn {
        match &self.inner {
            WriteInner::Pooled(conn) => conn,
            WriteInner::Owned(conn) => conn,
        }
    }
}

#[async_trait]
impl WriteConnection for WriteConn<'_> {
    /// Account balance deltas are collected for the whole database transaction and written once
    /// per account just before it commits (`write_pending_balances`), instead of one UPDATE per
    /// change: the same few account rows were updated 3.2 times per staging entry.
    ///
    /// Inside a transaction already, runs `f` on the same connection without a savepoint. Every
    /// caller propagates an error out of the outer transaction, which then rolls back, so the
    /// savepoint only added a SAVEPOINT and a RELEASE round trip (17% of recon's statements).
    async fn transaction<R, E, F, Fut>(&self, f: F) -> Result<R, E>
    where
        R: Send + 'static,
        E: From<DieselError> + Send + 'static,
        F: FnOnce(WriteConn<'static>) -> Fut + Send,
        Fut: Future<Output = Result<R, E>> + Send,
    {
        match &self.inner {
            WriteInner::Owned(conn) => {
                f(WriteConn::owned(same_connection(conn), self.pending_balances.clone())).await
            }
            WriteInner::Pooled(conn) => {
                conn.transaction_async(|conn| async move {
                    let pending_balances = Arc::new(PendingBalances::default());
                    let result =
                        f(WriteConn::owned(same_connection(&conn), Some(pending_balances.clone())))
                            .await?;
                    write_pending_balances(&conn, &pending_balances).await?;
                    Ok(result)
                })
                .await
            }
        }
    }

    fn pending_balances(&self) -> Option<&PendingBalances> {
        self.pending_balances.as_deref()
    }
}

/// A second handle to the connection `conn` (perf experiment). `async_bb8_diesel::Connection` is
/// a newtype over `Arc<Mutex<PgConnection>>` without a public clone; `transaction_async` itself
/// hands its closure such a second handle.
#[allow(unsafe_code)]
fn same_connection(conn: &PgPooledConn) -> PgPooledConn {
    const _: () = assert!(
        std::mem::size_of::<PgPooledConn>()
            == std::mem::size_of::<std::sync::Arc<std::sync::Mutex<PgConnection>>>()
    );
    // SAFETY: single-field newtype of the Arc; the clone adds a reference count.
    let arc = unsafe { &*(conn as *const PgPooledConn as *const std::sync::Arc<std::sync::Mutex<PgConnection>>) };
    unsafe { std::mem::transmute::<std::sync::Arc<std::sync::Mutex<PgConnection>>, PgPooledConn>(arc.clone()) }
}
