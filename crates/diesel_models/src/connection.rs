use std::future::Future;

use async_bb8_diesel::AsyncConnection;
use async_trait::async_trait;
use diesel::{result::Error as DieselError, PgConnection};

use crate::PgPooledConn;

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
            .transaction_async(|conn| f(WriteConn(WriteInner::Owned(conn))))
            .await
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
pub struct WriteConn<'a>(WriteInner<'a>);

// `Pooled` holds a guard borrowed from the pool. `Owned` holds the connection `transaction`
// hands its closure by value.
enum WriteInner<'a> {
    Pooled(PooledConn<'a>),
    Owned(PgPooledConn),
}

impl<'a> WriteConn<'a> {
    pub fn new(conn: PooledConn<'a>) -> Self {
        Self(WriteInner::Pooled(conn))
    }
}

impl ReadConnection for ReadConn<'_> {
    fn inner(&self) -> &PgPooledConn {
        &self.0
    }
}

impl ReadConnection for WriteConn<'_> {
    fn inner(&self) -> &PgPooledConn {
        match &self.0 {
            WriteInner::Pooled(conn) => conn,
            WriteInner::Owned(conn) => conn,
        }
    }
}

#[async_trait]
impl WriteConnection for WriteConn<'_> {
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
        match &self.0 {
            WriteInner::Owned(conn) => f(WriteConn(WriteInner::Owned(same_connection(conn)))).await,
            WriteInner::Pooled(conn) => {
                conn.transaction_async(|conn| f(WriteConn(WriteInner::Owned(conn))))
                    .await
            }
        }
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
