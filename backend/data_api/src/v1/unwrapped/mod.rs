mod db;
mod handlers;
mod models;
mod router;

pub use router::router;

#[cfg(test)]
mod tests;
