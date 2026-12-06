mod app;
pub mod handlers;
pub mod models;
pub mod resources;
pub mod respond;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;

pub use app::{configure, create};
