//! Everything Hallkeep keeps in Postgres: the migrations, all the SQL, and the walls that keep one
//! organization's rows from another. It depends on `core`, whose traits it implements, and on no
//! other crate of ours. No other crate writes SQL.

#[cfg(any(test, feature = "testing"))]
pub mod testing;
